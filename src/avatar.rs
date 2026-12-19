//! Only a small re-encoded thumbnail enters the database. Never serve uploaded
//! bytes, filenames, metadata, or a caller-supplied media type.
use crate::{
    auth::Credential,
    base::{App, Error, Result},
};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, header},
    response::IntoResponse,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{
    ImageDecoder,
    codecs::jpeg::{JpegDecoder, JpegEncoder},
};
use rusqlite::{Transaction, params};
use serde_json::{Value, json};
use std::io::Cursor;

fn thumbnail(data: &str) -> Result<Vec<u8>> {
    let invalid = || Error::bad("Expected a square JPEG up to 192 pixels");
    let bytes = STANDARD.decode(data).map_err(|_| invalid())?;
    let decoder = JpegDecoder::new(Cursor::new(bytes)).map_err(|_| invalid())?;
    let (w, h) = decoder.dimensions();
    if w != h || !(1..=192).contains(&w) {
        return Err(invalid());
    }
    let image = image::DynamicImage::from_decoder(decoder).map_err(|_| invalid())?;
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 90)
        .encode_image(&image)
        .map_err(|_| invalid())?;
    Ok(out)
}

pub fn update(tx: &Transaction, uid: i64, value: &Value) -> Result<()> {
    if value.is_null() {
        tx.execute("DELETE FROM avatars WHERE user_id=?", [uid])?;
    } else {
        let data = thumbnail(
            value
                .as_str()
                .ok_or_else(|| Error::bad("Expected image data"))?,
        )?;
        tx.execute("INSERT INTO avatars VALUES(?,?,1) ON CONFLICT(user_id) DO UPDATE SET image=excluded.image,version=avatars.version+1",params![uid,data])?;
    }
    Ok(())
}

const SHARED: &str = "SELECT DISTINCT other.user_id FROM members own
    JOIN members other ON other.workspace_id=own.workspace_id WHERE own.user_id=?1 UNION SELECT ?1";

pub fn directory(tx: &Transaction, uid: i64) -> Result<Value> {
    let mut stmt = tx.prepare_cached(&format!(
        "SELECT user_id,version FROM avatars WHERE user_id IN ({SHARED})"
    ))?;
    let mut versions = json!({});
    for row in stmt.query_map([uid], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
        let (user, version) = row?;
        versions[user.to_string()] = version.into();
    }
    Ok(versions)
}

pub fn colors(tx: &Transaction, uid: i64) -> Result<Value> {
    let mut stmt = tx.prepare_cached(&format!(
        "SELECT id,profile_color FROM users WHERE profile_color!='' AND id IN ({SHARED})"
    ))?;
    let mut map = json!({});
    for row in stmt.query_map([uid], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
        let (user, color) = row?;
        map[user.to_string()] = color.into();
    }
    Ok(map)
}

pub async fn show(
    State(app): State<App>,
    Path(uid): Path<i64>,
    headers: HeaderMap,
) -> Result<impl IntoResponse> {
    let cred = Credential::extract(&headers)?;
    let data = app
        .db
        .call(move |tx| {
            cred.session_id(tx)?;
            let actor = cred.resolve(tx, false)?;
            let sql =
                format!("SELECT image FROM avatars WHERE user_id=?2 AND user_id IN ({SHARED})");
            Ok(tx.query_row(&sql, [actor.user_id, uid], |r| r.get::<_, Vec<u8>>(0))?)
        })
        .await?;
    Ok(([(header::CONTENT_TYPE, "image/jpeg")], data))
}
