//! Only a small re-encoded thumbnail enters the database. Never serve uploaded
//! bytes, filenames, metadata, or a caller-supplied media type.
use crate::{
    auth::Credential,
    base::{App, Error, Result},
};
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, header},
    response::IntoResponse,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use hmac::{Hmac, KeyInit, Mac};
use image::{
    ImageDecoder, Rgb, RgbImage,
    codecs::jpeg::{JpegDecoder, JpegEncoder},
};
use rusqlite::{OptionalExtension, Transaction, params};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::Sha256;
use std::io::Cursor;
use subtle::ConstantTimeEq;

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

const FALLBACK_COLORS: [[u8; 3]; 10] = [
    [0xe0, 0x5a, 0x6d],
    [0xd9, 0x82, 0x2b],
    [0xc7, 0x9a, 0x1e],
    [0x2f, 0x9e, 0x66],
    [0x1e, 0x9a, 0x9a],
    [0x35, 0x84, 0xe4],
    [0x63, 0x66, 0xf1],
    [0x8b, 0x5c, 0xf6],
    [0xd6, 0x4f, 0x9a],
    [0x64, 0x74, 0x8b],
];

fn parse_rgb(hex: &str, uid: i64) -> [u8; 3] {
    if hex.len() == 7
        && hex.starts_with('#')
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&hex[1..3], 16),
            u8::from_str_radix(&hex[3..5], 16),
            u8::from_str_radix(&hex[5..7], 16),
        )
    {
        return [r, g, b];
    }
    FALLBACK_COLORS[uid.unsigned_abs() as usize % FALLBACK_COLORS.len()]
}

fn fallback_avatar_jpeg(uid: i64, profile_color: &str) -> Result<Vec<u8>> {
    let [r, g, b] = parse_rgb(profile_color, uid);
    let size = 128u32;
    let center = (size as f32 - 1.0) / 2.0;
    let mut img = RgbImage::new(size, size);
    let lum = 0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32;
    let fg = if lum > 150.0 {
        [0x18u8, 0x18, 0x25]
    } else {
        [0xffu8, 0xff, 0xff]
    };
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt() / center;
            // Subtle darker vignette near the edges + crisp minimalist user silhouette.
            let shade = (1.0 - dist * 0.18).clamp(0.76, 1.0);
            let head_dy = y as f32 - size as f32 * 0.37;
            let head = (dx * dx + head_dy * head_dy).sqrt() <= size as f32 * 0.17;
            let body_dy = y as f32 - size as f32 * 0.92;
            let body = (dx * dx / 1.15 + body_dy * body_dy).sqrt() <= size as f32 * 0.36;
            let pixel = if head || body {
                Rgb(fg)
            } else {
                Rgb([
                    (r as f32 * shade) as u8,
                    (g as f32 * shade) as u8,
                    (b as f32 * shade) as u8,
                ])
            };
            img.put_pixel(x, y, pixel);
        }
    }
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 88)
        .encode_image(&img)
        .map_err(|_| Error::internal())?;
    Ok(out)
}

pub fn sign_public(secret: &str, webhook_id: i64, user_id: i64, version: i64) -> Option<String> {
    if secret.is_empty() {
        return None;
    }
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).ok()?;
    mac.update(format!("v1:avatar:{webhook_id}:{user_id}:{version}").as_bytes());
    Some(hex::encode(mac.finalize().into_bytes()))
}

pub fn signed_public_url(
    origin: &str,
    secret: &str,
    webhook_id: i64,
    user_id: i64,
    version: i64,
) -> Option<String> {
    if !(origin.starts_with("https://") || origin.starts_with("http://")) || user_id <= 0 {
        return None;
    }
    let sig = sign_public(secret, webhook_id, user_id, version)?;
    Some(format!(
        "{origin}/api/v1/avatar/{user_id}/public?v={version}&w={webhook_id}&sig={sig}"
    ))
}

#[derive(Deserialize)]
pub struct PublicAvatarQuery {
    v: i64,
    w: i64,
    sig: String,
}

/// Serves a signed JPEG thumbnail for Discord webhook embeds without exposing
/// arbitrary user avatars publicly. Invalidated immediately if the webhook is disabled.
pub async fn show_public(
    State(app): State<App>,
    Path(uid): Path<i64>,
    Query(q): Query<PublicAvatarQuery>,
) -> Result<impl IntoResponse> {
    let data = app
        .db
        .call(move |tx| {
            let Some((secret, project_id)) = tx
                .query_row(
                    "SELECT secret,project_id FROM webhooks WHERE id=? AND disabled_at IS NULL",
                    [q.w],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
                )
                .optional()?
            else {
                return Err(Error::new("not_found", "Not found"));
            };
            let expected = sign_public(&secret, q.w, uid, q.v).ok_or_else(Error::auth)?;
            let provided = hex::decode(&q.sig).map_err(|_| Error::auth())?;
            let expected_bytes = hex::decode(&expected).map_err(|_| Error::internal())?;
            if !bool::from(expected_bytes.as_slice().ct_eq(provided.as_slice())) {
                return Err(Error::auth());
            }
            let visible: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM project_visibility WHERE user_id=? AND project_id=?)",
                [uid, project_id],
                |r| r.get(0),
            )?;
            if !visible {
                return Err(Error::new("not_found", "Not found"));
            }
            if let Some(bytes) = tx
                .query_row("SELECT image FROM avatars WHERE user_id=?", [uid], |r| {
                    r.get::<_, Vec<u8>>(0)
                })
                .optional()?
            {
                return Ok(bytes);
            }
            let color: String = tx
                .query_row("SELECT profile_color FROM users WHERE id=?", [uid], |r| {
                    r.get(0)
                })
                .optional()?
                .unwrap_or_default();
            fallback_avatar_jpeg(uid, &color)
        })
        .await?;
    Ok((
        [
            (header::CONTENT_TYPE, "image/jpeg"),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        data,
    ))
}
