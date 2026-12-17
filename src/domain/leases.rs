use super::*;
use sha2::{Digest, Sha256};
use uuid::Uuid;

fn expiry(v: &Value) -> Result<i64> {
    let ttl = int_or(v, "ttl_seconds", 900)?;
    if !(1..=86400).contains(&ttl) {
        return Err(Error::bad("ttl_seconds must be 1–86400"));
    }
    Ok(now() + ttl)
}

impl Context<'_, '_> {
    // A token owner can have several concurrent agent sessions. Never infer
    // possession from ownership alone: require the unguessable lease id as well.
    fn hash(&self, secret: &str) -> Vec<u8> {
        Sha256::digest(format!(
            "{}:{}:{}",
            self.actor.user_id,
            self.actor.token_id.unwrap_or(0),
            secret
        ))
        .to_vec()
    }
    pub(super) fn ensure_lease(
        &self,
        entity: &str,
        id: i64,
        v: &Value,
        required: bool,
    ) -> Result<()> {
        let hash:Option<Vec<u8>>=self.tx.query_row(
            "SELECT claim_hash FROM claims WHERE project_id=? AND entity=? AND entity_id=? AND expires_at>?",
            params![self.project,entity,id,now()],|r|r.get(0)).optional()?;
        match (hash, v.get("claim_id")) {
            (None, None) if !required => Ok(()),
            (Some(expected), Some(Value::String(provided))) if expected == self.hash(provided) => {
                Ok(())
            }
            _ => Err(conflict()),
        }
    }
    pub(super) fn clear_lease(&self, entity: &str, id: i64) -> Result<()> {
        self.tx.execute(
            "DELETE FROM claims WHERE project_id=? AND entity=? AND entity_id=?",
            params![self.project, entity, id],
        )?;
        Ok(())
    }

    pub(super) fn acquire(&self, entity: &str, id: i64, v: &Value) -> Result<Value> {
        let takeover = flag(v, "takeover")?;
        if takeover && !self.admin {
            return Err(Error::forbidden());
        }
        let files = strings(v, "files", 64, 512)?;
        let claim = Uuid::new_v4().to_string();
        let until = expiry(v)?;
        // No query-then-claim window. Even if a second writer is introduced,
        // SQLite's unique key protects the lease across connections.
        let changed=self.tx.execute(
            "INSERT INTO claims(project_id,entity,entity_id,claim_hash,actor,files,expires_at) VALUES(?,?,?,?,?,?,?)
             ON CONFLICT(entity,entity_id) DO UPDATE SET claim_hash=excluded.claim_hash,
             actor=excluded.actor,files=excluded.files,expires_at=excluded.expires_at
             WHERE claims.expires_at<=? OR ?",
            params![self.project,entity,id,self.hash(&claim),who(self.actor).to_string(),json!(files).to_string(),until,now(),takeover])?;
        if changed != 1 {
            return Err(conflict());
        }
        self.event(
            entity,
            id,
            if entity == "inbox" {
                "claim_inbox_item"
            } else {
                "claim_ticket"
            },
            &json!({"expires_at":until,"takeover":takeover,"files":files}),
        )?;
        Ok(json!({format!("{entity}_id"):id,"claim_id":claim,"expires_at":until}))
    }
    pub(super) fn claim_ticket(&self, id: i64, v: &Value) -> Result<Value> {
        let t = self.summary(id)?;
        if v.get("expected_revision").is_some() {
            revision(v, required_int(&t, "revision")?)?;
        }
        if t["archived"] == true
            || t["availability_reason"] == "blocked"
            || !matches!(t["category"].as_str(), Some("ready" | "active" | "review"))
        {
            return Err(conflict());
        }
        self.acquire("ticket", id, v)
    }
    pub(super) fn renew_or_release(&self, id: i64, v: &Value, renew: bool) -> Result<Value> {
        self.ensure_lease("ticket", id, v, true)?;
        if renew {
            let until = expiry(v)?;
            let changed=self.tx.execute("UPDATE claims SET expires_at=? WHERE entity='ticket' AND entity_id=? AND expires_at>?",[until,id,now()])?;
            if changed != 1 {
                return Err(conflict());
            }
            self.event("ticket", id, "renew_claim", &json!({"expires_at":until}))?;
            Ok(json!({"ticket_id":id,"claim_id":v["claim_id"],"expires_at":until}))
        } else {
            self.clear_lease("ticket", id)?;
            self.event("ticket", id, "release_ticket", &json!({}))?;
            Ok(json!({"ticket_id":id,"released":true}))
        }
    }
}
