// CreoPersona v1 の永続層（migration 018 の `user_persona`）。検証は `crate::persona` の純粋核が先に済ませ、
// ここは正規化済み JSON 文字列を出し入れするだけ。読み出しは再検証を通し、壊れた行は「未設定」として返す。
// spec 06 / design 08、creo mem_1CiExojnWA9R9RJ65vCAfL。
use serde::Deserialize;
use serde_json::{Value, json};

use super::Storage;

#[derive(Deserialize)]
struct Row {
    persona_json: String,
}

impl Storage {
    /// 本人の persona。未設定・壊れた行は `None`（クライアントは既定のプリセットへ倒す）。
    pub async fn get_persona(&self, usr_id: &str) -> anyhow::Result<Option<Value>> {
        let rows: Vec<Row> = self
            .room_query(
                "SELECT persona_json FROM type::record('user_persona', $usr)",
                json!({ "usr": usr_id }),
            )
            .await?;
        Ok(rows.into_iter().next().and_then(|r| {
            let parsed = crate::persona::parse_stored(&r.persona_json);
            if parsed.is_none() {
                tracing::warn!(
                    usr_id,
                    "user_persona row failed re-validation; treated as unset"
                );
            }
            parsed
        }))
    }

    /// 検証済み（`persona::validate_persona` の戻り値）だけを受け取る。1 人 1 行を丸ごと置き換える。
    pub async fn set_persona(&self, usr_id: &str, persona: &Value) -> anyhow::Result<()> {
        let persona_json = serde_json::to_string(persona)?;
        self.room_transaction(
            "BEGIN TRANSACTION;
            UPDATE type::record('user', $usr) SET membership_revision = (membership_revision ?? 0) + 1;
            IF array::len((SELECT VALUE usr_id FROM type::record('user', $usr) WHERE account_type = 'user')) = 0 {
                THROW 'rooms:forbidden';
            };
            UPSERT type::record('user_persona', $usr) SET
                usr_id = $usr, persona_json = $json, updated_at = time::now();
            COMMIT TRANSACTION;",
            json!({ "usr": usr_id, "json": persona_json }),
        )
        .await
    }

    /// 冪等。消したら `true`、元から無ければ `false`。
    pub async fn delete_persona(&self, usr_id: &str) -> anyhow::Result<bool> {
        let removed: Vec<Value> = self
            .room_query(
                "DELETE type::record('user_persona', $usr) RETURN BEFORE",
                json!({ "usr": usr_id }),
            )
            .await?;
        Ok(!removed.is_empty())
    }
}
