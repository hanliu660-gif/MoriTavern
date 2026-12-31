use serde::Deserialize;
use serde_json::Value;

/// 只有带着本次确认编号的决定才能继续已准备的请求。
pub enum ImageSubmission<T> {
    Decision {
        confirmation_id: String,
        confirmed_spend: bool,
    },
    Prepare(T),
}

// 不能使用 untagged 的回退匹配。带编号的回执一旦不合法，不能被当作新的生成任务。
impl<'de, T: serde::de::DeserializeOwned> Deserialize<'de> for ImageSubmission<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        fn present<'a, U: Deserialize<'a>, D: serde::Deserializer<'a>>(
            deserializer: D,
        ) -> Result<Option<U>, D::Error> {
            U::deserialize(deserializer).map(Some)
        }

        #[derive(Deserialize)]
        struct Submission {
            #[serde(default, deserialize_with = "present")]
            confirmation_id: Option<String>,
            #[serde(default, deserialize_with = "present")]
            confirmed_spend: Option<bool>,
            #[serde(flatten)]
            input: serde_json::Map<String, Value>,
        }
        let body = Submission::deserialize(deserializer)?;
        let Some(confirmation_id) = body.confirmation_id else {
            // 旧客户端单发的布尔值不能作为批准，仍然逐次向用户确认。
            return serde_json::from_value(Value::Object(body.input))
                .map(Self::Prepare)
                .map_err(D::Error::custom);
        };
        if confirmation_id.trim().is_empty() || !body.input.is_empty() {
            return Err(D::Error::custom("确认请求只能包含编号和本次决定"));
        }
        Ok(Self::Decision {
            confirmation_id,
            confirmed_spend: body
                .confirmed_spend
                .ok_or_else(|| D::Error::missing_field("confirmed_spend"))?,
        })
    }
}
