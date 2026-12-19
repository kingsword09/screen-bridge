//! Local direct-ICE diagnostic. Prints only fixed stages and candidate-type counts.

use screenbridge_internet_transport::{
    accept_offer, create_offer, finish_answer, finish_offer, CandidateTypeCounts, IceConfiguration,
    SelectedPath,
};
use serde_json::{json, Value};
use std::net::IpAddr;
use std::time::Duration;

fn counts(sdp: &str) -> Value {
    let mut result = CandidateTypeCounts::default();
    for line in sdp.lines() {
        let Some(candidate) = line.strip_prefix("a=candidate:") else {
            continue;
        };
        let fields: Vec<_> = candidate.split_ascii_whitespace().collect();
        match fields
            .get(7)
            .copied()
            .filter(|_| fields.get(6) == Some(&"typ"))
        {
            Some("host") => result.host += 1,
            Some("srflx") => result.server_reflexive += 1,
            Some("prflx") => result.peer_reflexive += 1,
            Some("relay") => result.relay += 1,
            _ => result.unknown += 1,
        }
    }
    json!({"host": result.host, "srflx": result.server_reflexive,
        "prflx": result.peer_reflexive, "relay": result.relay, "unknown": result.unknown})
}

fn host_address_kinds(sdp: &str) -> Value {
    let (mut literal_ip, mut mdns, mut other) = (0usize, 0usize, 0usize);
    for line in sdp.lines() {
        let Some(candidate) = line.strip_prefix("a=candidate:") else {
            continue;
        };
        let fields: Vec<_> = candidate.split_ascii_whitespace().collect();
        if fields.get(6) != Some(&"typ") || fields.get(7) != Some(&"host") {
            continue;
        }
        match fields.get(4).copied() {
            Some(address) if address.parse::<IpAddr>().is_ok() => literal_ip += 1,
            Some(address) if address.ends_with(".local") => mdns += 1,
            _ => other += 1,
        }
    }
    json!({"literal_ip": literal_ip, "mdns_local_name": mdns, "other": other})
}

fn finish_offer_failure_class(error: &anyhow::Error) -> &'static str {
    for cause in error.chain().map(ToString::to_string) {
        match cause.as_str() {
            "ICE data channel open timed out" => return "channel_open_timeout",
            "ICE data channel closed before opening" => return "channel_closed_before_open",
            "ICE data channel event stream ended before opening" => {
                return "channel_event_stream_ended"
            }
            "data arrived before channel attachment" => return "unexpected_data_before_open",
            _ => {}
        }
    }
    "other_finish_offer_failure"
}

async fn run(bind: &'static str, report: &mut Value) -> Result<(), &'static str> {
    report["stage"] = json!("create_offer");
    let (pending_offer, offer) = create_offer(IceConfiguration::default(), vec![bind])
        .await
        .map_err(|_| "create_offer_failed")?;
    report["offer_candidate_counts"] = counts(&offer.sdp);
    report["offer_host_address_kinds"] = host_address_kinds(&offer.sdp);
    report["stage"] = json!("accept_offer");
    let (pending_answer, answer) = accept_offer(IceConfiguration::default(), vec![bind], offer)
        .await
        .map_err(|_| "accept_offer_failed")?;
    report["answer_candidate_counts"] = counts(&answer.sdp);
    report["answer_host_address_kinds"] = host_address_kinds(&answer.sdp);
    report["stage"] = json!("finish_offer");
    let viewer = finish_offer(pending_offer, answer)
        .await
        .map_err(|error| finish_offer_failure_class(&error))?;
    report["stage"] = json!("finish_answer");
    let host = finish_answer(pending_answer)
        .await
        .map_err(|_| "finish_answer_failed")?;
    report["stage"] = json!("selected_path");
    let viewer_direct = viewer
        .selected_path()
        .await
        .map_err(|_| "selected_path_failed")?
        == Some(SelectedPath::Direct);
    let host_direct = host
        .selected_path()
        .await
        .map_err(|_| "selected_path_failed")?
        == Some(SelectedPath::Direct);
    report["viewer_selected_direct"] = json!(viewer_direct);
    report["host_selected_direct"] = json!(host_direct);
    if !viewer_direct || !host_direct {
        return Err("selected_path_not_direct");
    }
    report["stage"] = json!("control_echo");
    viewer
        .send_control(b"synthetic local direct probe")
        .await
        .map_err(|_| "control_send_failed")?;
    if host
        .receive_control()
        .await
        .map_err(|_| "control_receive_failed")?
        != b"synthetic local direct probe"
    {
        return Err("control_payload_mismatch");
    }
    report["control_echo_verified"] = json!(true);
    report["stage"] = json!("close");
    viewer.close().await.map_err(|_| "close_failed")?;
    host.close().await.map_err(|_| "close_failed")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{finish_offer_failure_class, host_address_kinds};

    #[test]
    fn host_candidate_address_classifier_exposes_only_address_kind_counts() {
        let sdp = concat!(
            "a=candidate:a 1 udp 1 192.0.2.1 4000 typ host\r\n",
            "a=candidate:b 1 udp 1 2001:db8::1 4001 typ host\r\n",
            "a=candidate:c 1 udp 1 01234567-89ab-cdef-0123-456789abcdef.local 4002 typ host\r\n",
            "a=candidate:d 1 udp 1 192.0.2.2 4003 typ srflx\r\n",
        );
        assert_eq!(
            host_address_kinds(sdp),
            serde_json::json!({"literal_ip": 2, "mdns_local_name": 1, "other": 0})
        );
    }

    #[test]
    fn finish_offer_error_classifier_never_returns_untrusted_text() {
        let timeout = anyhow::anyhow!("remote 192.0.2.1 account private")
            .context("ICE data channel open timed out");
        assert_eq!(finish_offer_failure_class(&timeout), "channel_open_timeout");
        let unknown = anyhow::anyhow!("remote 192.0.2.1 account private");
        assert_eq!(
            finish_offer_failure_class(&unknown),
            "other_finish_offer_failure"
        );
    }
}

#[tokio::main(flavor = "multi_thread", worker_threads = 4)]
async fn main() {
    let (mode, bind) = match std::env::args().nth(1).as_deref() {
        Some("loopback") => ("loopback", "127.0.0.1:0"),
        Some("wildcard") => ("wildcard", "0.0.0.0:0"),
        _ => {
            println!(
                "{}",
                json!({"ready": false, "reason": "diagnostic_mode_required"})
            );
            std::process::exit(1);
        }
    };
    let mut report = json!({"scope": "local_no_signaling_direct_candidate_diagnostic", "mode": mode,
        "ready": false, "stage": "starting", "public_network_nat_ui_media_performance": "not_checked"});
    match tokio::time::timeout(Duration::from_secs(90), run(bind, &mut report)).await {
        Ok(Ok(())) => {
            report["ready"] = json!(true);
            report["stage"] = json!("completed");
        }
        Ok(Err(reason)) => report["reason"] = json!(reason),
        Err(_) => report["reason"] = json!("diagnostic_timeout"),
    }
    println!("{report}");
    if report["ready"] != true {
        std::process::exit(1);
    }
}
