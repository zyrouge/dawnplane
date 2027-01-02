use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use crate::models::validation::{ValidationError, require_non_empty};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenCodeRuntimeConfiguration {
    pub base_url: String,
}

impl OpenCodeRuntimeConfiguration {
    pub fn parse(value: &Value) -> Result<Self, ValidationError> {
        Self::parse_with_base_url(value).map(|(config, _)| config)
    }

    pub(crate) fn parse_with_base_url(value: &Value) -> Result<(Self, Url), ValidationError> {
        let config = Self::deserialize(value).map_err(|err| ValidationError::Invalid {
            field: "opencode runtime config",
            reason: err.to_string(),
        })?;
        require_non_empty("opencode base_url", &config.base_url)?;
        let url = Url::parse(&config.base_url).map_err(|err| ValidationError::Invalid {
            field: "opencode base_url",
            reason: err.to_string(),
        })?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(ValidationError::Invalid {
                field: "opencode base_url",
                reason: "must use http or https".into(),
            });
        }
        Ok((config, url))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenCodeAgentConfiguration {
    #[serde(default)]
    pub agent: Option<String>,
}

impl OpenCodeAgentConfiguration {
    pub fn parse(value: &Value) -> Result<Self, ValidationError> {
        let config = Self::deserialize(value).map_err(|err| ValidationError::Invalid {
            field: "opencode agent config",
            reason: err.to_string(),
        })?;
        if let Some(agent) = &config.agent {
            require_non_empty("opencode agent", agent)?;
        }
        Ok(config)
    }
}
