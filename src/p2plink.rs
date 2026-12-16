//! The data channel between the two sides of a one-to-one call ("main-channel", SCTP over the
//! call's DTLS), the person-to-person counterpart of `datalink`. A person's Teams sends its
//! shared screen only to a side that subscribes to it here (recorded with the web client on
//! 2026-12-01; cameras need nothing):
//!
//! 1. On open, each side states what it speaks: `{"type":"p2p-capability",
//!    "supportedProtocols":["video-subscription-v1"]}`.
//! 2. The viewer opens a handshake, `{"action":0,...,"handshakeId":<uuid>}`; the sharer agrees
//!    with `action` 9 and the same id.
//! 3. The viewer subscribes: `{"events":[{"type":0,"obj":{"tag":<the share's negotiation
//!    tag>}}]}`, the tag from the sharer's renegotiation (`<participant id>;ss_<n>`).
//!
//! The web client turns down a handshake opened towards it (`action` 10, `terminatedReason` 9),
//! and its own share still shows on the other side.
//!
//! Each frame is a header and a JSON object: `10 <header length> <kind> | seq (u16 BE) | 00 |
//! sender (u32 BE)`, then `00` in the 11-byte header or `01 | receiver (u32 BE)` in the 15-byte
//! one. Kinds: `a0` capability, `81` handshake, `80` events. Both sides name themselves
//! `0xfffffffe`; a handshake goes to `0xfffffffe` and a subscription to `0`.

use std::time::Duration;

use bytes::BytesMut;
use serde_json::Value;
use webrtc::data_channel::{DataChannel, DataChannelEvent, RTCDataChannelState};

const CAPABILITY: u8 = 0xa0;
const HANDSHAKE: u8 = 0x81;
const EVENTS: u8 = 0x80;
const SOMEONE: u32 = 0xffff_fffe;
/// How long a handshake waits for the other side's agreement.
const HANDSHAKE_WAIT: Duration = Duration::from_secs(10);

/// The call loop's side: ask for the other side's shared screen.
#[derive(Clone)]
pub struct P2pLink {
    subscribe: tokio::sync::mpsc::UnboundedSender<String>,
}

impl P2pLink {
    /// Subscribes to the share with this negotiation tag.
    pub fn subscribe(&self, tag: &str) {
        let _ = self.subscribe.send(tag.to_string());
    }
}

/// Runs the channel on the call's runtime until it closes.
pub fn start(rt: &tokio::runtime::Runtime, channel: std::sync::Arc<dyn DataChannel>) -> P2pLink {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    rt.spawn(run(channel, rx));
    P2pLink { subscribe: tx }
}

/// A handshake we opened, waiting for agreement before subscribing to `tag`.
struct Pending {
    id: String,
    tag: String,
    since: tokio::time::Instant,
}

async fn run(
    channel: std::sync::Arc<dyn DataChannel>,
    mut subscribe: tokio::sync::mpsc::UnboundedReceiver<String>,
) {
    let mut handshakes: u16 = 0;
    let mut events: u16 = 0;
    let mut pending: Vec<Pending> = Vec::new();
    // Subscriptions asked for before the channel opened.
    let mut waiting: Vec<String> = Vec::new();
    let mut open = matches!(channel.ready_state().await, Ok(RTCDataChannelState::Open));
    if open {
        hello(&channel).await;
    }
    loop {
        tokio::select! {
            event = channel.poll() => match event {
                Some(DataChannelEvent::OnOpen) => {
                    if !open {
                        open = true;
                        hello(&channel).await;
                        for tag in waiting.drain(..) {
                            pending.push(open_handshake(&channel, &mut handshakes, tag).await);
                        }
                    }
                }
                Some(DataChannelEvent::OnMessage(m)) => {
                    let Some((kind, seq, message)) = parse(&m.data) else {
                        crate::call::call_log(&format!("call channel: unknown frame {}", hex(&m.data[..m.data.len().min(16)])));
                        continue;
                    };
                    match kind {
                        HANDSHAKE => {
                            let Some(inner) = handshake_of(&message) else { continue };
                            let id = inner["handshakeId"].as_str().unwrap_or_default().to_string();
                            match inner["action"].as_i64() {
                                // Theirs: turned down as the web client does.
                                Some(0) => {
                                    crate::call::call_log("call channel: the other side opened a handshake; turning it down as the web client does");
                                    let _ = channel.send(frame(HANDSHAKE, seq, Some(SOMEONE), &handshake(10, 9, &id))).await;
                                }
                                Some(9) => match pending.iter().position(|p| p.id == id) {
                                    Some(i) => {
                                        let p = pending.remove(i);
                                        crate::call::call_log(&format!("call channel: subscribing to their share {}", p.tag));
                                        let body = subscription(&p.tag);
                                        let _ = channel.send(frame(EVENTS, events, Some(0), &body)).await;
                                        events = events.wrapping_add(1);
                                    }
                                    None => crate::call::call_log("call channel: agreement to a handshake we don't know"),
                                },
                                other => crate::call::call_log(&format!("call channel: handshake action {other:?}: {}", inner.to_string().chars().take(200).collect::<String>())),
                            }
                        }
                        _ => crate::call::call_log(&format!("call channel says ({kind:02x}) {}", message.to_string().chars().take(300).collect::<String>())),
                    }
                }
                Some(DataChannelEvent::OnClose) | None => {
                    crate::call::call_log("call channel closed");
                    return;
                }
                Some(_) => {}
            },
            Some(tag) = subscribe.recv() => {
                if open {
                    pending.push(open_handshake(&channel, &mut handshakes, tag).await);
                } else {
                    crate::call::call_log("call channel: not open yet; subscribing once it is");
                    waiting.push(tag);
                }
            }
            _ = tokio::time::sleep(Duration::from_secs(1)) => {
                pending.retain(|p| {
                    let alive = p.since.elapsed() < HANDSHAKE_WAIT;
                    if !alive {
                        crate::call::call_log(&format!("call channel: no agreement to subscribe to {}", p.tag));
                    }
                    alive
                });
            }
        }
    }
}

async fn hello(channel: &std::sync::Arc<dyn DataChannel>) {
    crate::call::call_log("call channel open");
    let body = r#"{"type":"p2p-capability","supportedProtocols":["video-subscription-v1"]}"#;
    let _ = channel.send(frame(CAPABILITY, 0, None, body)).await;
}

async fn open_handshake(
    channel: &std::sync::Arc<dyn DataChannel>,
    count: &mut u16,
    tag: String,
) -> Pending {
    let id = crate::api::new_uuid();
    crate::call::call_log(&format!("call channel: asking to subscribe to {tag}"));
    let _ = channel
        .send(frame(
            HANDSHAKE,
            *count,
            Some(SOMEONE),
            &handshake(0, 0, &id),
        ))
        .await;
    *count = count.wrapping_add(1);
    Pending {
        id,
        tag,
        since: tokio::time::Instant::now(),
    }
}

/// A handshake message, its keys in the web client's order; the inner object travels as a
/// JSON string.
fn handshake(action: i64, reason: i64, id: &str) -> String {
    let inner = format!(
        r#"{{"action":{action},"terminatedReason":{reason},"handshakeId":{}}}"#,
        Value::from(id)
    );
    format!(r#"{{"type":0,"message":{}}}"#, Value::from(inner))
}

/// The subscription to a share, its keys in the web client's order.
fn subscription(tag: &str) -> String {
    format!(
        r#"{{"events":[{{"type":0,"obj":{{"tag":{}}}}}]}}"#,
        Value::from(tag)
    )
}

fn handshake_of(message: &Value) -> Option<Value> {
    serde_json::from_str(message["message"].as_str()?).ok()
}

/// A frame of `kind`; `receiver` makes the 15-byte header, without it the 11-byte one.
fn frame(kind: u8, seq: u16, receiver: Option<u32>, json: &str) -> BytesMut {
    let header: u8 = if receiver.is_some() { 15 } else { 11 };
    let mut out = BytesMut::with_capacity(header as usize + json.len());
    out.extend_from_slice(&[0x10, header, kind]);
    out.extend_from_slice(&seq.to_be_bytes());
    out.extend_from_slice(&[0]);
    out.extend_from_slice(&SOMEONE.to_be_bytes());
    match receiver {
        Some(r) => {
            out.extend_from_slice(&[1]);
            out.extend_from_slice(&r.to_be_bytes());
        }
        None => out.extend_from_slice(&[0]),
    }
    out.extend_from_slice(json.as_bytes());
    out
}

/// A frame's kind, sequence number and message.
fn parse(data: &[u8]) -> Option<(u8, u16, Value)> {
    if data.len() < 3 || data[0] != 0x10 {
        return None;
    }
    let header = data[1] as usize;
    let seq = u16::from_be_bytes(data.get(3..5)?.try_into().ok()?);
    let message: Value = serde_json::from_slice(data.get(header..)?).ok()?;
    Some((data[2], seq, message))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_like_the_web_client() {
        // Recorded 2026-12-01: the capability, a handshake and a subscription.
        let capability = frame(CAPABILITY, 0, None, "{}");
        assert_eq!(hex(&capability[..11]), "100ba0000000fffffffe00");
        let open = frame(HANDSHAKE, 3, Some(SOMEONE), "{}");
        assert_eq!(hex(&open[..15]), "100f81000300fffffffe01fffffffe");
        let events = frame(EVENTS, 1, Some(0), "{}");
        assert_eq!(hex(&events[..15]), "100f80000100fffffffe0100000000");
    }

    #[test]
    fn their_agreement_reads_back() {
        let agreed = [
            &[
                0x10, 0x0f, 0x81, 0, 0, 0, 0xff, 0xff, 0xff, 0xfe, 1, 0xff, 0xff, 0xff, 0xfe,
            ][..],
            handshake(9, 0, "abc").as_bytes(),
        ]
        .concat();
        let (kind, seq, message) = parse(&agreed).expect("a frame");
        assert_eq!((kind, seq), (HANDSHAKE, 0));
        let inner = handshake_of(&message).expect("its handshake");
        assert_eq!(
            (inner["action"].as_i64(), inner["handshakeId"].as_str()),
            (Some(9), Some("abc"))
        );
    }

    #[test]
    fn the_subscription_text_matches_the_recording() {
        assert_eq!(
            subscription("5497c9e1-d34f-4999-af80-46808bf62492;ss_1"),
            r#"{"events":[{"type":0,"obj":{"tag":"5497c9e1-d34f-4999-af80-46808bf62492;ss_1"}}]}"#
        );
    }

    #[test]
    fn the_handshake_text_matches_the_recording() {
        let text = handshake(0, 0, "7e8a048e-6128-46a4-b05a-78eaee3c3c89");
        assert_eq!(
            text,
            r#"{"type":0,"message":"{\"action\":0,\"terminatedReason\":0,\"handshakeId\":\"7e8a048e-6128-46a4-b05a-78eaee3c3c89\"}"}"#
        );
    }
}
