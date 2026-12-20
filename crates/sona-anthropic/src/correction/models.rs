//! Runtime model discovery. No built-in model list and no default model.
use serde_json::{json, Value};
use sona_core::{Error, Result};

/// Smallest output limit Sona can work with.
const MIN_OUTPUT: u64 = 1024;

/// Effort levels as reported by the Models API, lowest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Effort {
    Low,
    Medium,
    High,
    XHigh,
    Max,
}

impl Effort {
    const ALL: [Self; 5] = [Self::Low, Self::Medium, Self::High, Self::XHigh, Self::Max];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::XHigh => "xhigh",
            Self::Max => "max",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.as_str() == value)
    }
}

/// A model Sona can drive for correction, with the request settings derived from
/// its reported capabilities. Hosts persist it with `to_json` for offline use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnthropicModel {
    pub id: String,
    pub display_name: String,
    /// Output limit reported by the API.
    pub max_tokens: u64,
    /// Lowest supported effort, or None if the model takes no effort setting.
    pub effort: Option<Effort>,
}

fn supported(v: &Value) -> bool {
    v.get("supported").and_then(Value::as_bool) == Some(true)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.bytes().all(|c| c.is_ascii_graphic())
}

impl AnthropicModel {
    /// Read one entry of `GET /v1/models`. None if Sona cannot drive the model.
    pub(crate) fn from_api(v: &Value) -> Option<Self> {
        if v.get("type")
            .and_then(Value::as_str)
            .is_some_and(|t| t != "model")
        {
            return None;
        }
        let id = v.get("id")?.as_str()?;
        let max_tokens = v.get("max_tokens")?.as_u64()?;
        if !valid_id(id) || max_tokens < MIN_OUTPUT {
            return None;
        }
        let effort = v
            .get("capabilities")
            .and_then(|c| c.get("effort"))
            .filter(|e| supported(e))
            .and_then(|e| {
                Effort::ALL
                    .into_iter()
                    .find(|level| e.get(level.as_str()).is_some_and(supported))
            });
        let display_name = v
            .get("display_name")
            .and_then(Value::as_str)
            .filter(|n| !n.trim().is_empty())
            .unwrap_or(id);
        Some(Self {
            id: id.to_owned(),
            display_name: display_name.to_owned(),
            max_tokens,
            effort,
        })
    }

    fn to_value(&self) -> Value {
        json!({
            "id": self.id,
            "display_name": self.display_name,
            "max_tokens": self.max_tokens,
            "effort": self.effort.map(Effort::as_str),
        })
    }

    fn from_value(v: &Value) -> Result<Self> {
        let text = |key| v.get(key).and_then(Value::as_str).ok_or(Error::Storage);
        let id = text("id")?;
        let max_tokens = v
            .get("max_tokens")
            .and_then(Value::as_u64)
            .filter(|&n| n >= MIN_OUTPUT)
            .ok_or(Error::Storage)?;
        let effort = match v.get("effort") {
            None | Some(Value::Null) => None,
            Some(e) => Some(e.as_str().and_then(Effort::parse).ok_or(Error::Storage)?),
        };
        if !valid_id(id) {
            return Err(Error::Storage);
        }
        Ok(Self {
            id: id.to_owned(),
            display_name: text("display_name")?.to_owned(),
            max_tokens,
            effort,
        })
    }

    /// Stored selection. Contains no credential and no dictation content.
    pub fn to_json(&self) -> String {
        self.to_value().to_string()
    }

    pub fn from_json(data: &str) -> Result<Self> {
        Self::from_value(&serde_json::from_str(data).map_err(|_| Error::Storage)?)
    }

    /// Cached model list for the selection dialog without network access.
    pub fn list_to_json(models: &[Self]) -> String {
        Value::Array(models.iter().map(Self::to_value).collect()).to_string()
    }

    pub fn list_from_json(data: &str) -> Result<Vec<Self>> {
        match serde_json::from_str(data).map_err(|_| Error::Storage)? {
            Value::Array(items) => items.iter().map(Self::from_value).collect(),
            _ => Err(Error::Storage),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(effort: Value) -> Value {
        json!({
            "type": "model",
            "id": "claude-test-1",
            "display_name": "Claude Test 1",
            "created_at": "2026-01-01T00:00:00Z",
            "max_input_tokens": 1000000,
            "max_tokens": 128000,
            "capabilities": {
                "thinking": {"supported": true, "types": {"adaptive": {"supported": true}}},
                "effort": effort,
                "future_capability": {"supported": true}
            }
        })
    }

    #[test]
    fn lowest_supported_effort_is_chosen() {
        let m = AnthropicModel::from_api(&entry(json!({
            "supported": true,
            "low": {"supported": false},
            "medium": {"supported": true},
            "max": {"supported": true}
        })))
        .unwrap();
        assert_eq!(m.effort, Some(Effort::Medium));
        assert_eq!(m.display_name, "Claude Test 1");
        let none = AnthropicModel::from_api(&entry(json!({"supported": false}))).unwrap();
        assert_eq!(none.effort, None);
    }

    #[test]
    fn unusable_entries_are_not_offered() {
        let mut no_limit = entry(json!({"supported": false}));
        no_limit.as_object_mut().unwrap().remove("max_tokens");
        let mut tiny = entry(json!({"supported": false}));
        tiny["max_tokens"] = json!(256);
        let mut bad_id = entry(json!({"supported": false}));
        bad_id["id"] = json!("claude test");
        let mut other = entry(json!({"supported": false}));
        other["type"] = json!("embedding");
        for v in [no_limit, tiny, bad_id, other, json!(null)] {
            assert_eq!(AnthropicModel::from_api(&v), None);
        }
    }

    #[test]
    fn cache_round_trip_and_rejection() {
        let models = vec![
            AnthropicModel::from_api(&entry(
                json!({"supported": true, "low": {"supported": true}}),
            ))
            .unwrap(),
            AnthropicModel::from_api(&entry(json!({"supported": false}))).unwrap(),
        ];
        let cached = AnthropicModel::list_to_json(&models);
        assert_eq!(AnthropicModel::list_from_json(&cached).unwrap(), models);
        let one = models[0].to_json();
        assert_eq!(AnthropicModel::from_json(&one).unwrap(), models[0]);
        for bad in [
            "",
            "{}",
            "[1]",
            r#"{"id":"x","display_name":"x","max_tokens":4096,"effort":"turbo"}"#,
        ] {
            assert_eq!(AnthropicModel::from_json(bad), Err(Error::Storage));
        }
        assert_eq!(AnthropicModel::list_from_json("{}"), Err(Error::Storage));
    }
}
