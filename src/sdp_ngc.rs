//! Teams' call service exchanges SDP in its own dialect, `application/sdp-ngc-1.0`. The web
//! client converts both ways around a standard WebRTC stack; these are the same rewrites,
//! learned by diffing what the service sent with what the browser applied.

/// The media stream id of our screen-share track, which marks its section.
pub const SHARE_STREAM: &str = "notteams-share";
/// Teams' label for a screen-share section.
pub const SHARE_LABEL: &str = "applicationsharing-video";

/// Standard WebRTC offer → the dialect the call service expects.
pub fn to_ngc(sdp: &str) -> String {
    let lines: Vec<&str> = sdp
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| !l.is_empty())
        .collect();
    // The m-line and c-line carry the best candidate's address, as the web client sends: the
    // relay when there is one, then the public address, then a host address (container
    // bridges like Docker's 172.17.0.1 last, nobody else can reach them).
    let rank = |typ: &str, ip: &str| match typ {
        "relay" => 0,
        "srflx" => 1,
        _ if ip.starts_with("172.17.") || ip.starts_with("172.18.") => 3,
        _ => 2,
    };
    let host = lines
        .iter()
        .filter_map(|l| {
            let f: Vec<&str> = l.strip_prefix("a=candidate:")?.split_whitespace().collect();
            (f.len() >= 8 && f[2].eq_ignore_ascii_case("udp") && !f[4].contains(':'))
                .then(|| (rank(f[7], f[4]), f[4].to_string(), f[5].to_string()))
        })
        .min_by_key(|c| c.0)
        .map(|(_, ip, port)| (ip, port));
    // Teams clients expect the DTLS fingerprint in every media section, as the web client
    // writes it, not once for the whole session.
    let fingerprint = lines
        .iter()
        .find(|l| l.starts_with("a=fingerprint:"))
        .map(|l| l.to_string());
    let mut in_media = false;
    // Each media section's own kind and SSRC, for the lines Teams wants after its `a=mid`.
    let mut section_info = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        if let Some(m) = l.strip_prefix("m=") {
            let kind = m.split_whitespace().next().unwrap_or("").to_string();
            let section = lines[i + 1..].iter().take_while(|x| !x.starts_with("m="));
            let ssrc = section.clone().find_map(|x| {
                x.strip_prefix("a=ssrc:")?
                    .split_whitespace()
                    .next()
                    .map(str::to_string)
            });
            // Our screen-share track is the one in the stream named SHARE_STREAM.
            let share = section
                .clone()
                .any(|x| x.starts_with("a=msid:") && x.contains(SHARE_STREAM));
            section_info.push((kind, ssrc, share));
        }
    }

    let mut out = Vec::new();
    let mut section = 0usize;
    let mut data = false;
    // A section the answer declines (port 0) stays declined, written as Teams does: the
    // m-line with port 0 and its mid, nothing else. Given the best candidate's port like the
    // others, it would read as accepted, with no transport or codecs to go with it.
    let mut declined = false;
    for line in &lines {
        if line.starts_with("m=") {
            declined = line.split_whitespace().nth(1) == Some("0");
            if declined {
                section += 1;
                data = false;
                let f: Vec<&str> = line.split_whitespace().collect();
                let kind = f[0].trim_start_matches("m=");
                let kind = if kind == "application" {
                    "x-data"
                } else {
                    kind
                };
                out.push(format!("m={kind} 0 RTP/SAVP {}", f.get(3).unwrap_or(&"0")));
                continue;
            }
        }
        if declined {
            if line.starts_with("a=mid:") {
                out.push(line.to_string());
            }
            continue;
        }
        if line.starts_with("a=candidate:") && line.contains(" tcp ") {
            continue;
        }
        // With rtcp-mux only component 1 is used; the web client sends no others.
        if line.starts_with("a=candidate:") && line.split_whitespace().nth(1) == Some("2") {
            continue;
        }
        if *line == "a=end-of-candidates" || (line.starts_with("a=fingerprint:") && !in_media) {
            continue;
        }
        if line.starts_with("a=fingerprint:") {
            continue;
        }
        // The data channel's section, written the way the web client sends it.
        if let Some(rest) = line.strip_prefix("m=application ") {
            section += 1;
            data = true;
            let port = host
                .as_ref()
                .map(|(_, p)| p.as_str())
                .unwrap_or_else(|| rest.split(' ').next().unwrap_or("9"));
            out.push(format!("m=x-data {port} RTP/SAVP 127 126"));
            continue;
        }
        if line.starts_with("m=") {
            data = false;
        }
        if data {
            if line.starts_with("c=") {
                out.push(match &host {
                    Some((ip, _)) => format!("c=IN IP4 {ip}"),
                    None => line.to_string(),
                });
                let ssrc = rand::random::<u32>() >> 1;
                out.extend([
                    "a=x-data-protocol:sctp".to_string(),
                    format!("a=x-ssrc-range:{ssrc}-{ssrc}"),
                    "a=rtpmap:127 x-data/90000".into(),
                    "a=rtpmap:126 rtx/90000".into(),
                    "a=fmtp:126 apt=127".into(),
                ]);
                continue;
            }
            out.push(line.to_string());
            if line.starts_with("a=setup:") {
                out.extend(fingerprint.iter().cloned());
            }
            if line.starts_with("a=mid:") {
                out.extend(["a=sendrecv", "a=rtcp-mux", "a=label:data"].map(str::to_string));
            }
            continue;
        }
        if line.starts_with("m=") {
            section += 1;
            let mut f: Vec<String> = line.split_whitespace().map(str::to_string).collect();
            if f.len() > 2 {
                if let Some((_, port)) = &host {
                    f[1] = port.clone();
                }
                f[2] = "RTP/SAVP".into();
            }
            out.push(f.join(" "));
            continue;
        }
        if line.starts_with("m=") {
            in_media = true;
        }
        if line.starts_with("a=setup:") {
            out.push(line.to_string());
            out.extend(fingerprint.iter().cloned());
            continue;
        }
        if line.starts_with("c=IN IP4")
            && let Some((ip, port)) = &host
        {
            out.push(format!("c=IN IP4 {ip}"));
            out.push(format!("a=rtcp:{port}"));
            continue;
        }
        if let Some(rest) = line.strip_prefix("a=extmap:") {
            out.push(format!("a=extmap:{}", rest.replace('/', "\\")));
            continue;
        }
        out.push(line.to_string());
        if line.starts_with("s=") {
            out.push("b=CT:4000".into());
        }
        if line.starts_with("a=mid:") {
            let (kind, ssrc, share) = section
                .checked_sub(1)
                .and_then(|i| section_info.get(i))
                .cloned()
                .unwrap_or_default();
            let video = kind == "video";
            out.push(format!(
                "a=label:{}",
                if share {
                    SHARE_LABEL
                } else if video {
                    "main-video"
                } else {
                    "main-audio"
                }
            ));
            if let Some(s) = ssrc {
                out.push(format!("a=x-ssrc-range:{s}-{s}"));
            }
            out.push(
                if video {
                    "a=x-signaling-fb:* x-message app send:src recv:src,vc"
                } else {
                    "a=x-signaling-fb:* x-message app recv:dsh"
                }
                .into(),
            );
        }
    }
    unique_foundations(&mut out);
    out.join("\r\n") + "\r\n"
}

/// Gives every distinct candidate its own foundation, the same one in each section that repeats
/// it. The WebRTC stack shares one foundation among its public (or relay) candidates from
/// different local addresses, which ICE doesn't allow; Teams devices then didn't answer the
/// offer at all (tested 2026-11-24 with a person's phone and desktop).
fn unique_foundations(lines: &mut [String]) {
    let mut ids: std::collections::HashMap<String, usize> = Default::default();
    for line in lines.iter_mut() {
        let Some(rest) = line
            .strip_prefix("a=candidate:")
            .and_then(|c| c.split_once(' '))
            .map(|(_, rest)| rest.to_string())
        else {
            continue;
        };
        let next = ids.len();
        let n = *ids.entry(rest.clone()).or_insert(next);
        *line = format!("a=candidate:{} {rest}", 1000 + n);
    }
}

/// The call service's answer → standard SDP a WebRTC stack accepts.
pub fn from_ngc(sdp: &str) -> String {
    let mut out = Vec::new();
    // A section the media processor declined (port 0) comes without its `a=mid`, which a
    // WebRTC stack refuses; ours are numbered by position, so it's restored from there.
    let mut section: Option<usize> = None;
    let mut has_mid = true;
    // In the data channel's section only the transport lines carry over; a WebRTC stack
    // wants its SCTP port, which Teams leaves out.
    let mut data = false;
    // A turned-off section whose own codec lines were replaced.
    let mut skip_codecs = false;
    let finish_data = |out: &mut Vec<String>, data: bool| {
        if data
            && !out
                .iter()
                .rev()
                .take_while(|l| !l.starts_with("m="))
                .any(|l| l.starts_with("a=sctp-port:"))
        {
            out.push("a=sctp-port:5000".into());
        }
    };
    let lines: Vec<&str> = sdp
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| !l.is_empty())
        .collect();
    for line in lines {
        if line.starts_with("m=") {
            if let (Some(n), false) = (section, has_mid) {
                out.push(format!("a=mid:{n}"));
            }
            finish_data(&mut out, data);
            section = Some(section.map_or(0, |n| n + 1));
            has_mid = false;
            skip_codecs = false;
            data = line.starts_with("m=x-data ");
            if data {
                let port = line.split(' ').nth(1).unwrap_or("9");
                out.push(format!(
                    "m=application {port} UDP/DTLS/SCTP webrtc-datachannel"
                ));
            } else if line.starts_with("m=video 0 ") {
                // Turned off, naming a codec of Teams' own (34) that a WebRTC stack refuses
                // the whole answer over; H.264's number from our offers instead.
                out.extend(
                    [
                        "m=video 0 UDP/TLS/RTP/SAVPF 107",
                        "a=rtpmap:107 H264/90000",
                        "a=fmtp:107 packetization-mode=1;profile-level-id=42e01f",
                        "a=inactive",
                    ]
                    .map(str::to_string),
                );
                skip_codecs = true;
                continue;
            } else {
                out.push(line.replacen(" RTP/SAVP ", " UDP/TLS/RTP/SAVPF ", 1));
            }
            continue;
        }
        if skip_codecs
            && (line.starts_with("a=rtpmap:")
                || line.starts_with("a=fmtp:")
                || line.starts_with("a=rtcp-fb:")
                || matches!(
                    line,
                    "a=sendrecv" | "a=sendonly" | "a=recvonly" | "a=inactive"
                ))
        {
            continue;
        }
        if data {
            const KEEP: [&str; 8] = [
                "c=",
                "a=setup:",
                "a=mid:",
                "a=ice-",
                "a=fingerprint:",
                "a=candidate:",
                "a=sctp-port:",
                "a=max-message-size:",
            ];
            if !KEEP.iter().any(|k| line.starts_with(k)) {
                continue;
            }
        }
        if line.starts_with("a=mid:") {
            has_mid = true;
        }
        if let Some(c) = line.strip_prefix("a=candidate:") {
            // `tcp-pass`/`tcp-act` candidates and the `MTURNID` suffix are Teams-only; the
            // UDP candidates are all a call needs.
            let f: Vec<&str> = c.split_whitespace().collect();
            if f.len() < 8 || !f[2].eq_ignore_ascii_case("udp") {
                continue;
            }
            let end = f.iter().position(|t| *t == "MTURNID").unwrap_or(f.len());
            out.push(format!("a=candidate:{}", f[..end].join(" ")));
            continue;
        }
        // Teams answers the RID extensions too, then tags packets with stream ids we never
        // declared; a WebRTC stack takes those for unknown simulcast layers and drops them.
        if line.starts_with("a=extmap:") && line.contains("rtp-stream-id") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("a=extmap:") {
            out.push(format!("a=extmap:{}", rest.replace('\\', "/")));
            continue;
        }
        if let Some(rest) = line.strip_prefix("a=rtpmap:") {
            let (pt, codec) = rest.split_once(' ').unwrap_or((rest, ""));
            let codec = match codec.to_ascii_uppercase().as_str() {
                "RED/8000" => "red/48000/2".to_string(),
                c if c.starts_with("OPUS/") => codec.to_ascii_lowercase(),
                _ => codec.to_string(),
            };
            out.push(format!("a=rtpmap:{pt} {codec}"));
            continue;
        }
        // The range holds the SSRCs Teams will send on this m-line. The media processor sends a
        // section's stream on the range's first SSRC (its retransmissions 50 above, named by an
        // `a=ssrc-group:FID` when RTX was negotiated), whichever source it forwards there. The
        // WebRTC stack only routes SSRCs the SDP declares (or simulcast rids), so declare it.
        if let Some(range) = line.strip_prefix("a=x-ssrc-range:") {
            if let Some((a, _)) = range.split_once('-') {
                out.push(format!("a=ssrc:{a} cname:teams{a}"));
                out.push(format!("a=ssrc:{a} msid:teams-{a} teams-{a}"));
            }
            continue;
        }
        if line.starts_with("a=x-") {
            continue;
        }
        out.push(line.to_string());
    }
    if let (Some(n), false) = (section, has_mid) {
        out.push(format!("a=mid:{n}"));
    }
    finish_data(&mut out, data);
    out.join("\r\n") + "\r\n"
}

/// Our id on the data channel: the `x-source-streamid` of the answer's `x-data` section.
#[allow(dead_code)]
pub fn data_stream_id(ngc: &str) -> Option<u32> {
    let mut in_data = false;
    for line in ngc.lines().map(|l| l.trim_end_matches('\r')) {
        if line.starts_with("m=") {
            in_data = line.starts_with("m=x-data");
        } else if in_data && let Some(v) = line.strip_prefix("a=x-source-streamid:") {
            return v.trim().parse().ok();
        }
    }
    None
}

/// An offer from Teams' media processor (incoming calls) → what a WebRTC stack accepts,
/// plus what's needed to shape our answer: it offers SDES keys alongside the DTLS
/// fingerprint, RTP/AVP, two-component candidates and a Teams-only `x-data` section.
pub struct OfferConversion {
    pub sdp: String,
    /// The offer's transport for audio, mirrored in our answer.
    pub proto: String,
    /// Sections we can't take (`m=x-data`...), to be declined in the answer with port 0.
    pub declined: Vec<(String, String)>,
    /// The first SSRC of the other side's screen-share section while it's sending, so its
    /// video can be shown as a shared screen rather than a camera.
    pub share_ssrc: Option<u32>,
    /// Every section's mid in the offer's order, which the answer keeps.
    pub mids: Vec<String>,
    /// The offer is a person's: sections off are answered as their Teams writes them, label and
    /// no mid; the media processor's get their mid.
    pub from_person: bool,
    /// Sections offered turned off (port 0) that the WebRTC stack was given anyway, so it
    /// knows their mids: written turned off in the answer whatever it made of them.
    pub turned_off: Vec<(String, String)>,
}

pub fn offer_from_mp(sdp: &str) -> OfferConversion {
    offer_to_std(sdp, false)
}

/// Whether an offer's audio section has G.711 µ-law (static payload type 0, or named in an
/// rtpmap). Teams clients offer it; another NotTeams offers only Opus.
pub fn offers_pcmu(sdp: &str) -> bool {
    let mut in_audio = false;
    for line in sdp.lines() {
        let line = line.trim_end();
        if let Some(rest) = line.strip_prefix("m=") {
            in_audio = rest.starts_with("audio ");
            if in_audio && rest.split_whitespace().skip(3).any(|pt| pt == "0") {
                return true;
            }
        } else if in_audio
            && line.starts_with("a=rtpmap:")
            && line.to_ascii_uppercase().contains(" PCMU/8000")
        {
            return true;
        }
    }
    false
}

/// An offer from the other side of a one-to-one call (renegotiation: the other person turned
/// video on...) → standard SDP: its audio and video sections kept, Teams-only ones declined.
pub fn peer_offer(sdp: &str) -> OfferConversion {
    offer_to_std(sdp, true)
}

fn offer_to_std(sdp: &str, keep_video: bool) -> OfferConversion {
    let lines: Vec<&str> = sdp
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| !l.is_empty())
        .collect();
    let first_m = lines
        .iter()
        .position(|l| l.starts_with("m="))
        .unwrap_or(lines.len());
    let mut sections: Vec<Vec<&str>> = Vec::new();
    for l in &lines[first_m..] {
        if l.starts_with("m=") {
            sections.push(Vec::new());
        }
        if let Some(sec) = sections.last_mut() {
            sec.push(l);
        }
    }
    // A turned-off section (port 0, e.g. the camera while the other side shares its screen)
    // comes without its `a=mid`; our sections are numbered by position, so it's restored.
    let mids: Vec<String> = sections
        .iter()
        .enumerate()
        .map(|(n, sec)| {
            sec.iter()
                .find_map(|l| l.strip_prefix("a=mid:"))
                .map(str::to_string)
                .unwrap_or_else(|| n.to_string())
        })
        .collect();
    let port_of = |sec: &Vec<&str>| sec[0].split_whitespace().nth(1).unwrap_or("0").to_string();
    // Only a share section the other side sends on is their share: while we share, their offers
    // carry ours too, receive-only from their side.
    let sends = |sec: &Vec<&str>| !sec.iter().any(|l| *l == "a=recvonly" || *l == "a=inactive");
    let share_ssrc = sections
        .iter()
        .filter(|sec| {
            port_of(sec) != "0"
                && sends(sec)
                && sec.iter().any(|l| *l == format!("a=label:{SHARE_LABEL}"))
        })
        .find_map(|sec| {
            sec.iter().find_map(|l| {
                l.strip_prefix("a=x-ssrc-range:")?
                    .split('-')
                    .next()?
                    .parse::<u32>()
                    .ok()
            })
        });
    // A WebRTC stack takes one ICE username and password for all its sections, and some
    // Teams clients give each section its own. Inside the caller's bundle the sections share
    // the first one's transport anyway, so their credentials are aligned to it below. A
    // section outside the bundle with credentials of its own is a transport we can't take: it
    // is declined, with every section after it, since the answer lists the kept ones first.
    let head = &lines[..first_m];
    let caller_bundle: Vec<&str> = head
        .iter()
        .find_map(|l| l.strip_prefix("a=group:BUNDLE "))
        .map(|m| m.split_whitespace().collect())
        .unwrap_or_default();
    let ice = |sec: &Vec<&str>| {
        let find = |key: &str| {
            sec.iter()
                .chain(head)
                .find_map(|l| l.strip_prefix(key))
                .map(str::to_string)
        };
        (find("a=ice-ufrag:"), find("a=ice-pwd:"))
    };
    let mut transport: Option<(Option<String>, Option<String>)> = None;
    let mut cut = false;
    let mut kept = Vec::new();
    let mut kept_mids: Vec<String> = Vec::new();
    let mut declined: Vec<(usize, String, String)> = Vec::new();
    let mut proto = "RTP/AVP".to_string();
    for (n, sec) in sections.iter().enumerate() {
        let m: Vec<&str> = sec[0].split_whitespace().collect();
        let audio = m.first() == Some(&"m=audio");
        // A person's Teams offers a data channel too, and asks for it again until it's taken;
        // it shares its screen only once it is (seen 2026-11-30).
        // A data section that's off is declined like any other that can't be taken: webrtc-rs
        // skips a kind it doesn't know, which would leave our answer a section short.
        let data_on = m.first() == Some(&"m=x-data") && port_of(sec) != "0";
        let wanted = (audio && kept.is_empty())
            || (keep_video && (m.first() == Some(&"m=video") || data_on));
        if wanted && !cut && port_of(sec) != "0" {
            match &transport {
                None => transport = Some(ice(sec)),
                Some(first) if *first != ice(sec) && !caller_bundle.contains(&mids[n].as_str()) => {
                    cut = true
                }
                Some(_) => {}
            }
        }
        if wanted && !cut {
            if audio {
                proto = m.get(2).unwrap_or(&"RTP/AVP").to_string();
            }
            kept.push(sec.clone());
            kept_mids.push(mids[n].clone());
        } else {
            let pt = m.get(3).unwrap_or(&"0");
            // A person's Teams writes a section that's off with its label and no mid, and looks
            // for its screen-share section by that label to share on (it shared nothing after
            // ours ended while our answers left the label out, 2026-12-01).
            let off = if keep_video {
                off_form(sec)
            } else {
                format!("{} 0 {} {pt}", m[0], m.get(2).unwrap_or(&"RTP/AVP"))
            };
            declined.push((n, off, mids[n].clone()));
        }
    }
    declined.sort_by_key(|(n, ..)| *n);
    let declined: Vec<(String, String)> = declined
        .into_iter()
        .map(|(_, mline, mid)| (mline, mid))
        .collect();
    let (ufrag, pwd) = transport.unwrap_or((None, None));
    // Only sections in use are bundled.
    let bundled: Vec<String> = kept
        .iter()
        .zip(&kept_mids)
        .filter(|(sec, _)| port_of(sec) != "0")
        .map(|(_, mid)| mid.clone())
        .collect();

    let mut out = Vec::new();
    for l in &lines[..first_m] {
        if l.starts_with("a=group:BUNDLE") {
            out.push(format!("a=group:BUNDLE {}", bundled.join(" ")));
        } else if let (true, Some(ufrag)) = (l.starts_with("a=ice-ufrag:"), &ufrag) {
            out.push(format!("a=ice-ufrag:{ufrag}"));
        } else if let (true, Some(pwd)) = (l.starts_with("a=ice-pwd:"), &pwd) {
            out.push(format!("a=ice-pwd:{pwd}"));
        } else if !l.starts_with("a=x-") {
            out.push(l.to_string());
        }
    }
    let mut turned_off = Vec::new();
    for (sec, mid) in kept.iter().zip(&kept_mids) {
        // A turned-off video section names a codec of Teams' own (34) that a WebRTC stack
        // refuses the whole offer over ("payload type not found"); it gets one the stack knows,
        // and stays off in the answer. It states no direction: webrtc-rs then leaves the section
        // alone, where `inactive` would stop our transceiver for good, and our screen share,
        // which takes its section back for the next share, sent nothing more (2026-12-01).
        if port_of(sec) == "0" && sec[0].starts_with("m=video") {
            out.extend([
                "m=video 0 UDP/TLS/RTP/SAVPF 107".to_string(),
                format!("a=mid:{mid}"),
                "a=rtpmap:107 H264/90000".into(),
                "a=fmtp:107 packetization-mode=1;profile-level-id=42e01f".into(),
            ]);
            turned_off.push((off_form(sec), mid.clone()));
            continue;
        }
        if sec[0].starts_with("m=x-data") && port_of(sec) != "0" {
            out.extend(data_section(sec, mid, ufrag.as_deref(), pwd.as_deref()));
            continue;
        }
        let has_setup = sec.iter().any(|l| l.starts_with("a=setup:"));
        let has_mid = sec.iter().any(|l| l.starts_with("a=mid:"));
        for (n, l) in sec.iter().enumerate() {
            if n == 0 {
                let mut f: Vec<String> = l.split_whitespace().map(str::to_string).collect();
                if f.len() > 2 {
                    f[2] = "UDP/TLS/RTP/SAVPF".into();
                }
                out.push(f.join(" "));
                if !has_mid {
                    out.push(format!("a=mid:{mid}"));
                }
                continue;
            }
            if l.starts_with("a=crypto:") || l.starts_with("a=rtcp:") {
                continue;
            }
            if let (Some(_), Some(ufrag)) = (l.strip_prefix("a=ice-ufrag:"), &ufrag) {
                out.push(format!("a=ice-ufrag:{ufrag}"));
                continue;
            }
            if let (Some(_), Some(pwd)) = (l.strip_prefix("a=ice-pwd:"), &pwd) {
                out.push(format!("a=ice-pwd:{pwd}"));
                continue;
            }
            if let Some(c) = l.strip_prefix("a=candidate:") {
                let f: Vec<&str> = c.split_whitespace().collect();
                if f.len() < 8 || f[1] != "1" || !f[2].eq_ignore_ascii_case("udp") {
                    continue;
                }
                let end = f.iter().position(|t| *t == "MTURNID").unwrap_or(f.len());
                out.push(format!("a=candidate:{}", f[..end].join(" ")));
                continue;
            }
            if let Some(rest) = l.strip_prefix("a=extmap:") {
                out.push(format!("a=extmap:{}", rest.replace('\\', "/")));
                continue;
            }
            // An offering client sends from the start of its block (the web client declares
            // that SSRC, with no mid extension to route by otherwise).
            if let Some(range) = l.strip_prefix("a=x-ssrc-range:") {
                if let Some((a, _)) = range.split_once('-') {
                    out.push(format!("a=ssrc:{a} cname:teams{a}"));
                    out.push(format!("a=ssrc:{a} msid:teams-{a} teams-{a}"));
                }
                continue;
            }
            if l.starts_with("a=extmap:") && l.contains("rtp-stream-id") {
                continue;
            }
            if l.starts_with("a=x-") || l.starts_with("a=rtcp-fb:* x-") {
                continue;
            }
            out.push(l.to_string());
        }
        if !has_setup {
            out.push("a=setup:actpass".into());
        }
        let directions = ["a=sendrecv", "a=sendonly", "a=recvonly", "a=inactive"];
        if !sec.iter().any(|l| directions.contains(l)) {
            out.push("a=sendrecv".into());
        }
    }
    OfferConversion {
        sdp: out.join("\r\n") + "\r\n",
        proto,
        declined,
        share_ssrc,
        mids,
        turned_off,
        from_person: keep_video,
    }
}

/// A Teams `x-data` section → the WebRTC data channel section it stands for: its transport
/// lines (ICE credentials aligned like the others'), plus the SCTP port Teams leaves out.
fn data_section(sec: &[&str], mid: &str, ufrag: Option<&str>, pwd: Option<&str>) -> Vec<String> {
    let port = sec[0].split_whitespace().nth(1).unwrap_or("9");
    let mut out = vec![
        format!("m=application {port} UDP/DTLS/SCTP webrtc-datachannel"),
        format!("a=mid:{mid}"),
    ];
    for l in &sec[1..] {
        if l.starts_with("c=") || l.starts_with("a=fingerprint:") || l.starts_with("a=setup:") {
            out.push(l.to_string());
        } else if let Some(c) = l.strip_prefix("a=candidate:") {
            let f: Vec<&str> = c.split_whitespace().collect();
            if f.len() >= 8 && f[1] == "1" && f[2].eq_ignore_ascii_case("udp") {
                let end = f.iter().position(|t| *t == "MTURNID").unwrap_or(f.len());
                out.push(format!("a=candidate:{}", f[..end].join(" ")));
            }
        } else if let Some(u) = l.strip_prefix("a=ice-ufrag:") {
            out.push(format!("a=ice-ufrag:{}", ufrag.unwrap_or(u)));
        } else if let Some(p) = l.strip_prefix("a=ice-pwd:") {
            out.push(format!("a=ice-pwd:{}", pwd.unwrap_or(p)));
        }
    }
    if !sec.iter().any(|l| l.starts_with("a=setup:")) {
        out.push("a=setup:actpass".into());
    }
    out.extend([
        "a=sctp-port:5000".to_string(),
        "a=max-message-size:262144".to_string(),
    ]);
    out
}

/// Our standard answer → Teams' dialect, with the sections we couldn't take declined.
pub fn answer_to_ngc(std_answer: &str, conv: &OfferConversion) -> String {
    let mut ngc = to_ngc(std_answer);
    ngc = ngc
        .lines()
        .map(|l| {
            if l.starts_with("m=audio") {
                l.replacen(" RTP/SAVP ", &format!(" {} ", conv.proto), 1)
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\r\n")
        + "\r\n";
    // An answer lists its sections in the offer's order. The WebRTC stack answered only the
    // sections it was given, so the declined ones go back into their places.
    let (head, sections) = split_sections(&ngc);
    let mut out: Vec<String> = head.iter().map(|l| l.to_string()).collect();
    let mut used = vec![false; sections.len()];
    for mid in &conv.mids {
        let answered = sections
            .iter()
            .position(|sec| mid_of(sec) == Some(mid.as_str()));
        if let Some(i) = answered {
            used[i] = true;
        }
        let off = conv
            .turned_off
            .iter()
            .chain(&conv.declined)
            .find(|(_, m)| m == mid);
        match (answered, off) {
            (Some(i), None) => out.extend(sections[i].iter().map(|l| l.to_string())),
            (_, Some((form, _))) if conv.from_person => {
                out.extend(form.split("\r\n").map(str::to_string))
            }
            (_, Some((mline, _))) => out.extend([mline.clone(), format!("a=mid:{mid}")]),
            (None, None) => {}
        }
    }
    for (sec, _) in sections.iter().zip(&used).filter(|(_, used)| !**used) {
        out.extend(sec.iter().map(|l| l.to_string()));
    }
    as_receiver(&(out.join("\r\n") + "\r\n"))
}

/// What the web client says it can receive over H.264 (recorded 2026-12-01): full HD, at 30
/// frames a second for a camera and 15 for a shared screen.
const CAMERA_RECEIVE: &str = "max-fs=8160;max-mbps=244800;max-fps=3000";
const SHARE_RECEIVE: &str = "max-fs=8160;max-mbps=135000;max-fps=1500";

/// Our SDP for a person's Teams, saying what we receive the way the web client does. Each
/// H.264 format states the web client's limits, not the ones the WebRTC stack carried over
/// from the other side's camera (`max-fs=240`, about 320x192: their screen share never came,
/// 2026-12-01). A section we only receive on lists no sending stream.
pub fn as_receiver(ngc: &str) -> String {
    let (head, sections) = split_sections(ngc);
    let mut out: Vec<String> = head.iter().map(|l| l.to_string()).collect();
    for sec in &sections {
        let share = sec.contains(&format!("a=label:{SHARE_LABEL}").as_str());
        let receive_only = sec
            .iter()
            .any(|l| matches!(*l, "a=recvonly" | "a=inactive"));
        let h264: Vec<&str> = sec
            .iter()
            .filter_map(|l| l.strip_prefix("a=rtpmap:"))
            .filter(|r| r.to_ascii_uppercase().contains("H264/"))
            .filter_map(|r| r.split(' ').next())
            .collect();
        for line in sec {
            if receive_only
                && (line.starts_with("a=x-ssrc-range:")
                    || line.starts_with("a=ssrc:")
                    || line.starts_with("a=msid:"))
            {
                continue;
            }
            match line.strip_prefix("a=fmtp:").and_then(|f| f.split_once(' ')) {
                Some((pt, params)) if h264.contains(&pt) => {
                    let mode = params
                        .split(';')
                        .find_map(|p| p.trim().strip_prefix("packetization-mode="))
                        .unwrap_or("1");
                    let limits = if share { SHARE_RECEIVE } else { CAMERA_RECEIVE };
                    out.push(format!("a=fmtp:{pt} level-asymmetry-allowed=1;packetization-mode={mode};profile-level-id=42e01f;{limits}"));
                }
                _ => out.push(line.to_string()),
            }
        }
    }
    out.join("\r\n") + "\r\n"
}

/// The sections of our answer to `conv`'s offer under the offer's mids, which the answer leaves
/// out of sections that are off.
pub fn answer_layout(ngc_answer: &str, conv: &OfferConversion) -> Layout {
    let (_, sections) = split_sections(ngc_answer);
    conv.mids
        .iter()
        .zip(sections)
        .map(|(mid, sec)| (mid.clone(), off_form(&sec)))
        .collect()
}

/// An SDP's lines before the first section, and each section's lines.
fn split_sections(sdp: &str) -> (Vec<&str>, Vec<Vec<&str>>) {
    let lines: Vec<&str> = sdp
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| !l.is_empty())
        .collect();
    let first = lines
        .iter()
        .position(|l| l.starts_with("m="))
        .unwrap_or(lines.len());
    let mut sections: Vec<Vec<&str>> = Vec::new();
    for l in &lines[first..] {
        if l.starts_with("m=") {
            sections.push(Vec::new());
        }
        if let Some(sec) = sections.last_mut() {
            sec.push(l);
        }
    }
    (lines[..first].to_vec(), sections)
}

fn mid_of<'a>(sec: &[&'a str]) -> Option<&'a str> {
    sec.iter().find_map(|l| l.strip_prefix("a=mid:"))
}

fn port_is_zero<S: AsRef<str>>(sec: &[S]) -> bool {
    sec.first()
        .and_then(|m| m.as_ref().split_whitespace().nth(1))
        == Some("0")
}

/// A section written declined in Teams' dialect: `m=<kind> 0 RTP/SAVP <first payload type>`.
fn declined_mline(mline: &str) -> String {
    let f: Vec<&str> = mline.split_whitespace().collect();
    let kind = f.first().map_or("m=video", |k| {
        if *k == "m=application" { "m=x-data" } else { k }
    });
    format!("{kind} 0 RTP/SAVP {}", f.get(3).unwrap_or(&"0"))
}

/// Gives each section of a Teams SDP that has no mid (a declined one) the mid of the section in
/// its place in `layout`. Named by position alone, a section we added (`0` after `audio_0`,
/// `video_1`, `data_2`) would get another name than ours.
pub fn name_sections(ngc: &str, layout: &[(String, String)]) -> String {
    let (head, sections) = split_sections(ngc);
    let mut out: Vec<String> = head.iter().map(|l| l.to_string()).collect();
    for (n, sec) in sections.iter().enumerate() {
        out.extend(sec.iter().map(|l| l.to_string()));
        if let (None, Some((mid, _))) = (mid_of(sec), layout.get(n)) {
            out.push(format!("a=mid:{mid}"));
        }
    }
    out.join("\r\n") + "\r\n"
}

/// The sections of a one-to-one call's session in the order both sides list them: each one's
/// mid, and how to write it off (`off_form`).
pub type Layout = Vec<(String, String)>;

/// The layout of an SDP in Teams' dialect; a section without a mid is named by its position,
/// as `from_ngc` names it.
pub fn layout(ngc: &str) -> Layout {
    let (_, sections) = split_sections(ngc);
    sections
        .iter()
        .enumerate()
        .map(|(n, sec)| {
            (
                mid_of(sec).map_or_else(|| n.to_string(), str::to_string),
                off_form(sec),
            )
        })
        .collect()
}

/// Our own offer in a running one-to-one call, in Teams' dialect, and its sections' mids in
/// order (`layout`): Teams writes a section that's off without its mid, so the mids are kept
/// beside it, to name the sections of the answer.
pub struct Reoffer {
    pub ngc: String,
    pub layout: Layout,
}

/// Our own offer in a running one-to-one call (sharing our screen) → Teams' dialect, as the web
/// client writes it (recorded 2026-12-01). The session's sections keep their places; the ones
/// our WebRTC stack never took, and a share section that stopped, are written off the way Teams
/// writes them: `m=<kind> 0 RTP/SAVP <type>` and the label, no mid. A new screen-share section
/// takes the place of a share section that's off, or comes last. Any other section the stack
/// adds (a camera nothing was negotiated for) goes off at the end, and one already off that the
/// session no longer has is left out. `role` is our side of the DTLS connection, which a
/// re-offer states instead of `actpass`.
pub fn reoffer_to_ngc(std_offer: &str, layout: &[(String, String)], role: Option<&str>) -> Reoffer {
    let ngc = to_ngc(std_offer);
    let (head, sections) = split_sections(&ngc);
    let label = format!("a=label:{SHARE_LABEL}");
    let share = |sec: &[&str]| sec.contains(&label.as_str());
    let stopped = |sec: &[&str]| share(sec) && (port_is_zero(sec) || sec.contains(&"a=inactive"));
    let off = |form: &str| form.split("\r\n").map(str::to_string).collect::<Vec<_>>();
    // Each section: its mid, its lines, and whether it's a share section that's off.
    let mut body: Vec<(String, Vec<String>, bool)> = Vec::new();
    for (mid, form) in layout {
        match sections
            .iter()
            .find(|sec| mid_of(sec) == Some(mid.as_str()))
        {
            Some(sec) if stopped(sec) => body.push((mid.clone(), off(&off_form(sec)), true)),
            Some(sec) => body.push((
                mid.clone(),
                sec.iter().map(|l| l.to_string()).collect(),
                false,
            )),
            None => body.push((mid.clone(), off(form), form.contains(&label))),
        }
    }
    for sec in &sections {
        let Some(mid) = mid_of(sec) else { continue };
        if layout.iter().any(|(m, _)| m == mid) || port_is_zero(sec) || stopped(sec) {
            continue;
        }
        let lines: Vec<String> = sec.iter().map(|l| l.to_string()).collect();
        if share(sec) {
            match body.iter_mut().find(|(_, _, share_off)| *share_off) {
                Some(place) => *place = (mid.to_string(), lines, false),
                None => body.push((mid.to_string(), lines, false)),
            }
        } else {
            body.push((mid.to_string(), off(&off_form(sec)), false));
        }
    }
    let live = |lines: &[String]| !port_is_zero(lines);
    let bundle: Vec<&str> = body
        .iter()
        .filter(|(_, lines, _)| live(lines))
        .map(|(mid, _, _)| mid.as_str())
        .collect();
    let mut out: Vec<String> = head
        .iter()
        .map(|l| {
            if l.starts_with("a=group:BUNDLE") {
                format!("a=group:BUNDLE {}", bundle.join(" "))
            } else {
                l.to_string()
            }
        })
        .collect();
    for (_, lines, _) in &body {
        for line in lines {
            match (line.as_str(), role) {
                ("a=setup:actpass", Some(role)) => out.push(format!("a=setup:{role}")),
                _ => out.push(line.clone()),
            }
        }
    }
    let layout = body
        .iter()
        .map(|(mid, lines, _)| {
            (
                mid.clone(),
                if live(lines) {
                    off_form(&lines.iter().map(String::as_str).collect::<Vec<_>>())
                } else {
                    lines.join("\r\n")
                },
            )
        })
        .collect();
    Reoffer {
        ngc: as_receiver(&(out.join("\r\n") + "\r\n")),
        layout,
    }
}

/// How a section is written when it's off: `m=<kind> 0 RTP/SAVP <type>` and its label (Teams'
/// own 34 for a screen share, as the web client writes it).
fn off_form(sec: &[&str]) -> String {
    let label = sec.iter().find(|l| l.starts_with("a=label:"));
    let mline = match label {
        Some(l) if l.ends_with(SHARE_LABEL) => "m=video 0 RTP/SAVP 34".to_string(),
        _ => declined_mline(sec[0]),
    };
    match label {
        Some(l) => format!("{mline}\r\n{l}"),
        None => mline,
    }
}

/// The other side's answer to our offer (`offered`: the `Reoffer`'s layout, made from
/// `std_offer`) → what our WebRTC stack takes: its own sections, in its own order. A section
/// declined in the answer comes without its mid, so it gets the one of the offer's section in
/// its place.
pub fn reoffer_answer(ngc_answer: &str, offered: &Layout, std_offer: &str) -> String {
    let std_answer = from_ngc(&name_sections(ngc_answer, offered));
    let (std_head, answered) = split_sections(&std_answer);
    let (_, ours) = split_sections(std_offer);
    let mut body: Vec<Vec<String>> = Vec::new();
    for sec in &ours {
        let Some(mid) = mid_of(sec) else { continue };
        match answered.iter().find(|a| mid_of(a) == Some(mid)) {
            Some(a) => body.push(a.iter().map(|l| l.to_string()).collect()),
            None => {
                let f: Vec<&str> = sec[0].split_whitespace().collect();
                body.push(vec![
                    format!(
                        "{} 0 {} {}",
                        f[0],
                        f.get(2).unwrap_or(&"UDP/TLS/RTP/SAVPF"),
                        f.get(3).unwrap_or(&"0")
                    ),
                    format!("a=mid:{mid}"),
                ]);
            }
        }
    }
    let bundle: Vec<&str> = body
        .iter()
        .filter(|sec| !port_is_zero(sec))
        .filter_map(|sec| sec.iter().find_map(|l| l.strip_prefix("a=mid:")))
        .collect();
    let mut out: Vec<String> = std_head
        .iter()
        .filter(|l| !l.starts_with("a=group:BUNDLE"))
        .map(|l| l.to_string())
        .collect();
    if !bundle.is_empty() {
        out.push(format!("a=group:BUNDLE {}", bundle.join(" ")));
    }
    out.extend(body.into_iter().flatten());
    out.join("\r\n") + "\r\n"
}

#[cfg(test)]
mod tests {
    #[test]
    fn g711_is_found_in_teams_offers_but_not_in_ours() {
        let teams = "v=0\r\nm=audio 3480 RTP/SAVP 109 108 104 102 9 111 18 0 8 103 97 13\r\na=rtpmap:111 opus/48000/2\r\n";
        let ours = "v=0\r\nm=audio 52581 RTP/SAVP 111\r\na=rtpmap:111 opus/48000/2\r\nm=video 52581 RTP/SAVP 107 0\r\n";
        let named = "m=audio 9 UDP/TLS/RTP/SAVPF 111 96\r\na=rtpmap:96 PCMU/8000\r\n";
        assert!(super::offers_pcmu(teams));
        assert!(
            !super::offers_pcmu(ours),
            "a 0 on the video line isn't G.711"
        );
        assert!(super::offers_pcmu(named));
    }

    use super::*;

    #[test]
    fn a_share_starting_mid_call_converts() {
        // A Teams desktop's renegotiation when it starts sharing: its camera section turned
        // off (port 0, no mid), the screen-share section sending (recorded 2026-11-25).
        let offer = "v=0\r\no=- 1 2 IN IP4 1.2.3.4\r\ns=-\r\nt=0 0\r\na=group:BUNDLE 0 2 3\r\n\
            m=audio 3480 RTP/SAVP 111\r\na=label:main-audio\r\na=mid:0\r\na=rtpmap:111 opus/48000/2\r\n\
            m=video 0 RTP/SAVP 34\r\n\
            m=video 3480 RTP/SAVP 102\r\na=x-ssrc-range:5000-5099\r\na=label:applicationsharing-video\r\na=mid:2\r\na=sendonly\r\na=rtpmap:102 H264/90000\r\n\
            m=x-data 3480 RTP/SAVP 127\r\na=label:data\r\na=mid:3\r\n";
        let c = peer_offer(offer);
        // Turned off, with a codec a WebRTC stack knows in place of Teams' 34.
        assert!(
            c.sdp.contains(
                "m=video 0 UDP/TLS/RTP/SAVPF 107\r\na=mid:1\r\na=rtpmap:107 H264/90000\r\n"
            ),
            "{}",
            c.sdp
        );
        let answer = answer_to_ngc(
            "v=0\r\ns=-\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\na=mid:0\r\nm=video 9 UDP/TLS/RTP/SAVPF 107\r\na=mid:1\r\na=inactive\r\n",
            &c,
        );
        assert!(
            answer.contains("m=video 0 RTP/SAVP 34\r\n") && !answer.contains("a=mid:1\r\n"),
            "stays off in the answer, as Teams writes it: {answer}"
        );
        assert_eq!(
            answer_layout(&answer, &c)[1].0,
            "1",
            "its mid kept beside the answer"
        );
        assert!(c.sdp.contains("a=group:BUNDLE 0 2 3\r\n"), "{}", c.sdp);
        assert!(
            c.sdp
                .contains("m=application 3480 UDP/DTLS/SCTP webrtc-datachannel\r\na=mid:3\r\n"),
            "their data channel is taken: {}",
            c.sdp
        );
        assert_eq!(c.share_ssrc, Some(5000));
        let stopped = offer.replace("m=video 3480 RTP/SAVP 102", "m=video 0 RTP/SAVP 102");
        assert_eq!(peer_offer(&stopped).share_ssrc, None);
    }

    /// An offer whose sections carry their own ICE credentials (`bundle` = the BUNDLE line).
    fn offer_with_ice(bundle: &str) -> String {
        format!(
            "v=0\r\no=- 1 2 IN IP4 1.2.3.4\r\ns=-\r\nt=0 0\r\n{bundle}\
            m=audio 3480 RTP/SAVP 111\r\na=mid:0\r\na=ice-ufrag:aaaa\r\na=ice-pwd:pwd-audio-0123456789ab\r\na=rtpmap:111 opus/48000/2\r\n\
            m=video 3480 RTP/SAVP 107\r\na=mid:1\r\na=ice-ufrag:bbbb\r\na=ice-pwd:pwd-video-0123456789ab\r\na=rtpmap:107 H264/90000\r\n\
            m=x-data 3480 RTP/SAVP 127\r\na=mid:2\r\n"
        )
    }

    #[test]
    fn a_data_section_that_is_off_is_declined() {
        let offer = "v=0\r\no=- 1 2 IN IP4 1.2.3.4\r\ns=-\r\nt=0 0\r\na=group:BUNDLE 0\r\n\
            m=audio 3480 RTP/SAVP 111\r\na=mid:0\r\na=rtpmap:111 opus/48000/2\r\n\
            m=x-data 0 RTP/SAVP 127\r\na=label:data\r\n";
        let c = peer_offer(offer);
        assert!(
            !c.sdp.contains("x-data") && !c.sdp.contains("m=application"),
            "{}",
            c.sdp
        );
        assert_eq!(
            c.declined
                .iter()
                .map(|(_, mid)| mid.as_str())
                .collect::<Vec<_>>(),
            ["1"]
        );
        let answer = answer_to_ngc(
            "v=0\r\ns=-\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\na=mid:0\r\n",
            &c,
        );
        assert_eq!(
            answer.matches("\r\nm=").count(),
            2,
            "every offered section answered: {answer}"
        );
        assert!(
            answer.ends_with("m=x-data 0 RTP/SAVP 127\r\na=label:data\r\n"),
            "in its place, as Teams writes it: {answer}"
        );
    }

    #[test]
    fn bundled_sections_share_one_set_of_ice_credentials() {
        let c = peer_offer(&offer_with_ice("a=group:BUNDLE 0 1 2\r\n"));
        let ufrags: Vec<&str> = c
            .sdp
            .lines()
            .filter_map(|l| l.strip_prefix("a=ice-ufrag:"))
            .collect();
        assert_eq!(ufrags, ["aaaa", "aaaa"], "{}", c.sdp);
        assert!(
            c.sdp.contains("m=video 3480 UDP/TLS/RTP/SAVPF 107"),
            "{}",
            c.sdp
        );
    }

    #[test]
    fn a_separate_transport_is_declined_in_order() {
        let c = peer_offer(&offer_with_ice(""));
        assert!(!c.sdp.contains("ice-ufrag:bbbb"), "{}", c.sdp);
        let mids: Vec<&str> = c.declined.iter().map(|(_, mid)| mid.as_str()).collect();
        assert_eq!(
            mids,
            ["1", "2"],
            "the camera before the data section, as offered"
        );
    }

    #[test]
    fn a_declined_section_stays_declined() {
        // Our answer to a caller's audio and camera, the camera declined (from a real call).
        let answer = "v=0\r\no=- 1 2 IN IP4 0.0.0.0\r\ns=-\r\nt=0 0\r\na=group:BUNDLE audio_0\r\n\
            m=audio 9 UDP/TLS/RTP/SAVPF 0\r\nc=IN IP4 0.0.0.0\r\na=setup:active\r\na=mid:audio_0\r\n\
            a=ice-ufrag:abcd\r\na=ice-pwd:0123456789abcdef01234567\r\na=rtcp-mux\r\na=rtpmap:0 PCMU/8000\r\n\
            a=candidate:1 1 udp 16777215 52.114.251.32 57441 typ relay raddr 10.5.0.139 rport 45444\r\n\
            m=video 0 UDP/TLS/RTP/SAVPF 0\r\nc=IN IP4 0.0.0.0\r\na=mid:video_1\r\n";
        let ngc = to_ngc(answer);
        assert!(ngc.contains("m=audio 57441 RTP/SAVP 0\r\n"), "{ngc}");
        let video = &ngc[ngc.find("m=video").expect("a video section")..];
        assert_eq!(video, "m=video 0 RTP/SAVP 0\r\na=mid:video_1\r\n");
    }

    #[test]
    fn we_say_we_receive_full_hd_and_send_nothing_where_we_only_receive() {
        let ngc = "v=0\r\nm=video 1 RTP/SAVP 107\r\na=mid:2\r\na=label:applicationsharing-video\r\na=x-ssrc-range:5-5\r\na=rtpmap:107 H264/90000\r\n\
                   a=fmtp:107 profile-level-id=42C02A;packetization-mode=1;max-mbps=3600;max-fs=240;max-br=208\r\na=ssrc:5 cname:x\r\na=recvonly\r\n\
                   m=video 1 RTP/SAVP 107\r\na=mid:1\r\na=x-ssrc-range:6-6\r\na=rtpmap:107 H264/90000\r\na=fmtp:107 packetization-mode=0;max-fs=240\r\na=sendrecv\r\n";
        let out = as_receiver(ngc);
        assert!(out.contains("a=fmtp:107 level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42e01f;max-fs=8160;max-mbps=135000;max-fps=1500\r\n"), "{out}");
        assert!(out.contains("a=fmtp:107 level-asymmetry-allowed=1;packetization-mode=0;profile-level-id=42e01f;max-fs=8160;max-mbps=244800;max-fps=3000\r\n"), "{out}");
        assert!(
            !out.contains("x-ssrc-range:5") && !out.contains("a=ssrc:5"),
            "{out}"
        );
        assert!(
            out.contains("x-ssrc-range:6"),
            "a section we send on keeps its stream: {out}"
        );
    }

    #[test]
    fn candidates_get_their_own_foundations() {
        let offer = "v=0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\na=mid:0\r\n\
            a=candidate:1484808619 1 udp 1694498815 93.99.216.214 56096 typ srflx raddr 172.17.0.1 rport 56096\r\n\
            a=candidate:1484808619 1 udp 1694498815 93.99.216.214 58954 typ srflx raddr 192.168.32.135 rport 58954\r\n\
            m=video 9 UDP/TLS/RTP/SAVPF 107\r\na=mid:1\r\n\
            a=candidate:1484808619 1 udp 1694498815 93.99.216.214 56096 typ srflx raddr 172.17.0.1 rport 56096\r\n";
        let ngc = to_ngc(offer);
        let foundations: Vec<&str> = ngc
            .lines()
            .filter_map(|l| l.strip_prefix("a=candidate:")?.split(' ').next())
            .collect();
        assert_eq!(foundations.len(), 3);
        assert_ne!(
            foundations[0], foundations[1],
            "different candidates, different foundations"
        );
        assert_eq!(
            foundations[0], foundations[2],
            "the same candidate keeps its foundation in every section"
        );
    }

    #[test]
    fn answer_becomes_standard() {
        let ngc = "v=0\r\nm=audio 3478 RTP/SAVP 111\r\na=rtpmap:111 OPUS/48000/2\r\n\
                   a=candidate:1 1 UDP 54001663 52.115.132.191 3478 typ relay raddr 10.0.16.253 rport 3478 MTURNID 11\r\n\
                   a=candidate:3 1 tcp-pass 18087935 52.115.132.191 3478 typ relay raddr 10.0.16.253 rport 3478\r\n\
                   a=extmap:2 http:\\\\www.webrtc.org\\experiments\\rtp-hdrext\\abs-send-time\r\na=x-ssrc-range:1000-1000\r\n";
        let std = from_ngc(ngc);
        assert!(std.contains("m=audio 3478 UDP/TLS/RTP/SAVPF 111"));
        assert!(std.contains("a=rtpmap:111 opus/48000/2"));
        assert!(std.contains("rport 3478\r\n"));
        assert!(!std.contains("tcp-pass") && !std.contains("MTURNID") && !std.contains("x-ssrc"));
        assert!(std.contains("a=ssrc:1000 cname:"));
        assert!(
            std.contains("a=extmap:2 http://www.webrtc.org/experiments/rtp-hdrext/abs-send-time")
        );
    }

    #[test]
    fn media_processor_offer_becomes_standard() {
        let mp = "v=0\r\ns=session\r\na=group:BUNDLE 1 2\r\nm=audio 52812 RTP/AVP 0 8\r\na=rtcp:52813\r\n\
                  a=candidate:1 1 UDP 2130706431 52.115.113.185 52812 typ srflx raddr 10.0.17.9 rport 52812\r\n\
                  a=candidate:1 2 UDP 2130705918 52.115.113.185 52813 typ srflx raddr 10.0.17.9 rport 52813\r\n\
                  a=candidate:2 1 tcp-act 2121006078 52.115.113.185 49152 typ srflx raddr 10.0.17.9 rport 49152\r\n\
                  a=mid:1\r\na=crypto:1 AES_CM_128_HMAC_SHA1_80 inline:abc\r\na=x-ssrc-range:7-7\r\n\
                  m=x-data 62530 RTP/AVP 127 126\r\na=mid:2\r\n";
        let c = offer_from_mp(mp);
        assert!(c.sdp.contains("a=group:BUNDLE 1\r\n"));
        assert!(c.sdp.contains("m=audio 52812 UDP/TLS/RTP/SAVPF 0 8"));
        assert!(c.sdp.contains("a=setup:actpass") && c.sdp.contains("a=ssrc:7 cname:"));
        assert!(
            !c.sdp.contains("crypto")
                && !c.sdp.contains("x-data")
                && !c.sdp.contains(" 2 UDP")
                && !c.sdp.contains("tcp-act")
        );
        assert_eq!(
            c.declined,
            vec![("m=x-data 0 RTP/AVP 127".to_string(), "2".to_string())]
        );
        let answer = answer_to_ngc(
            "v=0\r\ns=-\r\nm=audio 9 UDP/TLS/RTP/SAVPF 0\r\na=mid:1\r\n",
            &c,
        );
        assert!(answer.contains("m=audio 9 RTP/AVP 0"));
        assert!(answer.ends_with("m=x-data 0 RTP/AVP 127\r\na=mid:2\r\n"));
    }

    #[test]
    fn video_sections_get_their_own_label_and_ssrc() {
        let offer = "v=0\r\ns=-\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\na=mid:0\r\na=ssrc:1 cname:x\r\n\
                     m=video 9 UDP/TLS/RTP/SAVPF 107\r\na=mid:1\r\na=ssrc:2 cname:x\r\n";
        let ngc = to_ngc(offer);
        assert!(ngc.contains("a=mid:0\r\na=label:main-audio\r\na=x-ssrc-range:1-1"));
        assert!(ngc.contains("a=mid:1\r\na=label:main-video\r\na=x-ssrc-range:2-2\r\na=x-signaling-fb:* x-message app send:src recv:src,vc"));
    }

    #[test]
    fn video_slot_and_ssrc_block() {
        let ngc = "v=0\r\nm=audio 1 RTP/SAVP 111\r\na=x-source-streamid:2680\r\nm=video 1 RTP/SAVP 107\r\na=x-source-streamid:2681\r\na=x-ssrc-range:111713-111812\r\n";
        assert_eq!(video_stream_id(ngc), Some(2681));
        assert_eq!(receive_slot(ngc), None, "no mid in this snippet");
        let two = "m=video 1 RTP/SAVP 107\r\na=x-source-streamid:2681\r\na=mid:1\r\nm=video 1 RTP/SAVP 107\r\na=x-source-streamid:2682\r\na=mid:2\r\n";
        assert_eq!(receive_slot(two), Some(("2".to_string(), 2682)));
        let std = from_ngc(ngc);
        assert!(
            std.contains("a=ssrc:111713 cname:"),
            "a block's stream arrives on its first SSRC"
        );
        assert!(!std.contains("a=ssrc:111714"));
    }

    #[test]
    fn rid_extensions_are_dropped() {
        let ngc = "v=0\r\nm=video 1 RTP/SAVP 107\r\na=mid:2\r\na=extmap:1 urn:ietf:params:rtp-hdrext:sdes:mid\r\na=extmap:2 urn:ietf:params:rtp-hdrext:sdes:rtp-stream-id\r\na=extmap:3 urn:ietf:params:rtp-hdrext:sdes:repaired-rtp-stream-id\r\n";
        let std = from_ngc(ngc);
        assert!(std.contains("sdes:mid") && !std.contains("rtp-stream-id"));
    }

    #[test]
    fn declined_section_gets_its_mid_back() {
        let ngc = "v=0\r\nm=audio 1 RTP/SAVP 111\r\na=mid:0\r\nm=video 0 RTP/SAVP 107\r\n";
        let std = from_ngc(ngc);
        assert!(
            std.contains("m=video 0 UDP/TLS/RTP/SAVPF 107\r\na=rtpmap:107 H264/90000\r\n"),
            "{std}"
        );
        assert!(std.ends_with("a=inactive\r\na=mid:1\r\n"), "{std}");
    }

    #[test]
    fn offer_becomes_ngc() {
        let offer = "v=0\r\ns=-\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\nc=IN IP4 0.0.0.0\r\na=mid:0\r\n\
                     a=ssrc:42 cname:x\r\na=candidate:1 1 udp 2130706431 192.168.1.5 50000 typ host\r\n";
        let ngc = to_ngc(offer);
        assert!(ngc.contains("b=CT:4000"));
        assert!(ngc.contains("m=audio 50000 RTP/SAVP 111"));
        assert!(ngc.contains("c=IN IP4 192.168.1.5"));
        assert!(ngc.contains("a=x-ssrc-range:42-42"));
    }
}

/// One section of a Teams answer that others' video can be sent into: its mid, its
/// `a=x-source-streamid` (the `streamMsid` of a source request) and the first SSRC of its
/// range, which the media processor sends that video on.
#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    pub mid: String,
    pub stream: u32,
    pub ssrc: Option<u32>,
}

/// The receive slots of a Teams answer: every accepted video section after the first (our own
/// camera), or the only one.
pub fn receive_slots(ngc: &str) -> Vec<Slot> {
    let mut sections: Vec<Slot> = video_sections(ngc)
        .into_iter()
        .filter(|(_, share)| !share)
        .map(|(s, _)| s)
        .collect();
    if sections.len() > 1 {
        sections.remove(0);
    }
    sections
}

/// The answer's screen-share section, where others' shared screens are sent.
pub fn share_slot(ngc: &str) -> Option<Slot> {
    video_sections(ngc)
        .into_iter()
        .find(|(_, share)| *share)
        .map(|(s, _)| s)
}

/// Every accepted video section, with whether it's the screen-share one.
fn video_sections(ngc: &str) -> Vec<(Slot, bool)> {
    let mut sections: Vec<(Slot, bool)> = Vec::new();
    // The section being read: whether it's an accepted video one, its mid, stream id and
    // first SSRC, and whether it's the screen share.
    type Reading = (bool, Option<String>, Option<u32>, Option<u32>, bool);
    let mut cur: Option<Reading> = None;
    let flush = |cur: &mut Option<Reading>, out: &mut Vec<(Slot, bool)>| {
        if let Some((true, Some(mid), Some(stream), ssrc, share)) = cur.take() {
            out.push((Slot { mid, stream, ssrc }, share));
        }
    };
    for line in ngc.lines().map(|l| l.trim_end_matches('\r')) {
        if let Some(m) = line.strip_prefix("m=") {
            flush(&mut cur, &mut sections);
            let accepted = m.starts_with("video ") && m.split(' ').nth(1) != Some("0");
            cur = Some((accepted, None, None, None, false));
        } else if let Some((_, mid, stream, ssrc, share)) = cur.as_mut() {
            if line == format!("a=label:{SHARE_LABEL}") {
                *share = true;
            }
            if let Some(v) = line.strip_prefix("a=x-source-streamid:") {
                *stream = v.trim().parse().ok();
            } else if let Some(v) = line.strip_prefix("a=mid:") {
                *mid = Some(v.trim().to_string());
            } else if let Some(v) = line.strip_prefix("a=x-ssrc-range:") {
                *ssrc = v.split('-').next().and_then(|a| a.trim().parse().ok());
            }
        }
    }
    flush(&mut cur, &mut sections);
    sections
}

/// The first receive slot as (mid, stream id).
#[allow(dead_code)]
pub fn receive_slot(ngc: &str) -> Option<(String, u32)> {
    receive_slots(ngc)
        .into_iter()
        .next()
        .map(|s| (s.mid, s.stream))
}

/// One line per section for the call log: media, mid, direction, label, stream id and SSRC
/// range, e.g. `video mid 2 sendrecv main-video stream 629 ssrc 600-699`.
pub fn outline(ngc: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for line in ngc.lines().map(|l| l.trim_end_matches('\r')) {
        if let Some(m) = line.strip_prefix("m=") {
            out.push(m.split(' ').next().unwrap_or("").to_string());
            continue;
        }
        let Some(cur) = out.last_mut() else { continue };
        let a = line.strip_prefix("a=").unwrap_or("");
        let add = match a.split_once(':') {
            Some(("mid", v)) => format!("mid {v}"),
            Some(("label", v)) => v.to_string(),
            Some(("x-source-streamid", v)) => format!("stream {v}"),
            Some(("x-ssrc-range", v)) => format!("ssrc {v}"),
            None if matches!(a, "sendrecv" | "sendonly" | "recvonly" | "inactive") => a.to_string(),
            _ => continue,
        };
        cur.push(' ');
        cur.push_str(&add);
    }
    out.join("; ")
}

/// The `a=x-source-streamid` of the first video section of a Teams answer (our camera).
pub fn video_stream_id(ngc: &str) -> Option<u32> {
    let mut in_video = false;
    for line in ngc.lines().map(|l| l.trim_end_matches('\r')) {
        if line.starts_with("m=") {
            in_video = line.starts_with("m=video");
        } else if in_video && let Some(id) = line.strip_prefix("a=x-source-streamid:") {
            return id.trim().parse().ok();
        }
    }
    None
}
