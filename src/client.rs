// Copyright (C) 2026 yrmuq
// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

use crate::ha::{self, Entity};

#[derive(Debug)]
pub enum ClientCmd {
    Start(Session),
    Check,
    Call {
        entity: String,
        state: String,
        pressed: std::time::Instant,
    },
}

#[derive(Clone, Debug)]
pub struct Session {
    pub url: String,
    pub token: String,
    pub webhook_id: String,
    pub device_id: String,
    pub device_name: String,
}

#[derive(Clone, Debug)]
pub enum ClientEv {
    Status(u32),
    StatusDetail(u32, String),
    Registered(String),
    Entities(Vec<Entity>),
    State(Entity),
    Notify {
        title: String,
        message: String,
        image: Option<String>,
    },
    Shot {
        id: String,
        path: String,
    },
    Connection(u32),
    Checked,
}

pub fn spawn(mut cmds: mpsc::UnboundedReceiver<ClientCmd>, out: mpsc::UnboundedSender<ClientEv>) {
    tokio::spawn(async move {
        let mut session: Option<Session> = None;
        loop {
            if session.is_none() {
                match cmds.recv().await {
                    Some(ClientCmd::Start(next)) => session = Some(next),
                    Some(ClientCmd::Check | ClientCmd::Call { .. }) => {
                        let _ = out.send(ClientEv::Status(26));
                    }
                    None => return,
                }
                continue;
            }
            let current = session.clone().unwrap();
            match run_once(current, &mut cmds, &out).await {
                Loop::Stop => return,
                Loop::Wait => {
                    session = None;
                }
                Loop::Retry {
                    session: next,
                    immediate,
                } => {
                    session = Some(next);
                    if !immediate {
                        let delay = tokio::time::sleep(Duration::from_secs(5));
                        tokio::pin!(delay);
                        loop {
                            tokio::select! {
                                _ = &mut delay => break,
                                cmd = cmds.recv() => match cmd {
                                    Some(ClientCmd::Start(next)) => {session=Some(next);break;}
                                    Some(ClientCmd::Check) => break,
                                    Some(ClientCmd::Call { .. }) => {}
                                    None => return,
                                }
                            }
                        }
                    }
                }
            }
        }
    });
}

enum Loop {
    Retry { session: Session, immediate: bool },
    Wait,
    Stop,
}

async fn run_once(
    mut session: Session,
    cmds: &mut mpsc::UnboundedReceiver<ClientCmd>,
    out: &mpsc::UnboundedSender<ClientEv>,
) -> Loop {
    let _ = out.send(ClientEv::Connection(21));
    if session.webhook_id.is_empty() {
        match register(&session).await {
            Ok(webhook) => {
                session.webhook_id = webhook.clone();
                let _ = out.send(ClientEv::Registered(webhook));
            }
            Err(error) => {
                let (status, wait) = match error {
                    RegistrationError::Status(id) => (id, matches!(id, 27 | 110)),
                    RegistrationError::Http(code) => {
                        let _ = out.send(ClientEv::StatusDetail(117, code.to_string()));
                        (118, false)
                    }
                };
                let _ = out.send(ClientEv::Connection(status));
                return if wait {
                    Loop::Wait
                } else {
                    Loop::Retry {
                        session,
                        immediate: false,
                    }
                };
            }
        }
    }
    let url = match ha::ws_url(&session.url) {
        Ok(url) => url,
        Err(_) => {
            let _ = out.send(ClientEv::Connection(110));
            return Loop::Wait;
        }
    };
    let socket = match tokio::time::timeout(Duration::from_secs(15), connect_async(&url)).await {
        Ok(Ok((socket, _))) => socket,
        failure => {
            let id = if failure.is_err() { 111 } else { 28 };
            let _ = out.send(ClientEv::Connection(id));
            return Loop::Retry {
                session,
                immediate: false,
            };
        }
    };
    let (mut write, mut read) = socket.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    let writer = tokio::spawn(async move {
        while let Some(text) = rx.recv().await {
            if write.send(Message::Text(text.into())).await.is_err() {
                break;
            }
        }
    });
    let mut next_id = 0i64;
    let mut push_id: Option<i64> = None;
    let mut state_id: Option<i64> = None;
    let mut pending: Vec<(i64, &'static str)> = Vec::new();
    let mut service_ids: Vec<(i64, String)> = Vec::new();
    let mut ready = false;
    let mut ready_at = std::time::Instant::now();
    let mut heartbeat = tokio::time::interval(Duration::from_secs(30));
    heartbeat.tick().await;
    let mut last_received = tokio::time::Instant::now();
    let mut probe_id = None;
    let probe_timeout = tokio::time::sleep(Duration::ZERO);
    tokio::pin!(probe_timeout);
    let send = |tx: &mpsc::UnboundedSender<String>, id: i64, mut body: Value| {
        if let Some(map) = body.as_object_mut() {
            map.insert("id".into(), json!(id));
        }
        let _ = tx.send(body.to_string());
    };
    loop {
        tokio::select! {
            cmd = cmds.recv() => {
                match cmd {
                    Some(ClientCmd::Start(next)) => {
                        writer.abort();
                        return Loop::Retry { session: next, immediate: true };
                    }
                    Some(ClientCmd::Check) => {
                        if ready && probe_id.is_none() {
                            next_id += 1;
                            probe_id = Some(next_id);
                            probe_timeout.as_mut().reset(tokio::time::Instant::now() + Duration::from_secs(5));
                            send(&tx, next_id, json!({"type": "ping"}));
                        }
                    }
                    Some(ClientCmd::Call { entity, state, pressed }) => {
                        if ready && pressed >= ready_at {
                            send_service(&tx, &mut next_id, &mut service_ids, out, &entity, &state);
                        }
                    }
                    None => {
                        writer.abort();
                        return Loop::Stop;
                    }
                }
            }
            _ = &mut probe_timeout, if probe_id.is_some() => {
                let _ = out.send(ClientEv::Connection(113));
                writer.abort();
                return Loop::Retry { session, immediate: false };
            }
            _ = heartbeat.tick() => {
                if !ready {
                    let _ = out.send(ClientEv::Connection(112));
                    writer.abort();
                    return Loop::Retry { session, immediate: false };
                }
                if last_received.elapsed() >= Duration::from_secs(90) {
                    let _ = out.send(ClientEv::Connection(113));
                    writer.abort();
                    return Loop::Retry { session, immediate: false };
                }
                next_id += 1;
                send(&tx, next_id, json!({"type": "ping"}));
            }
            incoming = read.next() => {
                let Some(Ok(message)) = incoming else {
                    let _ = out.send(ClientEv::Connection(24));
                    writer.abort();
                    return Loop::Retry { session, immediate: false };
                };
                last_received = tokio::time::Instant::now();
                if matches!(message, Message::Close(_)) {
                    let _ = out.send(ClientEv::Connection(24));
                    writer.abort();
                    return Loop::Retry { session, immediate: false };
                }
                let Message::Text(text) = message else { continue };
                let Ok(data) = serde_json::from_str::<Value>(text.as_str()) else { continue };
                let kind = data.get("type").and_then(Value::as_str).unwrap_or("");
                match kind {
                    "auth_required" => {
                        let _ = tx.send(json!({"type": "auth", "access_token": session.token}).to_string());
                    }
                    "auth_invalid" => {
                        let _ = out.send(ClientEv::Connection(27));
                        writer.abort();
                        return Loop::Wait;
                    }
                    "auth_ok" => {
                        next_id += 1;
                        push_id = Some(next_id);
                        pending.push((next_id, "push"));
                        send(&tx, next_id, json!({"type": "mobile_app/push_notification_channel", "webhook_id": session.webhook_id, "support_confirm": true}));
                        next_id += 1;
                        pending.push((next_id, "states"));
                        send(&tx, next_id, json!({"type": "get_states"}));
                        next_id += 1;
                        state_id = Some(next_id);
                        pending.push((next_id, "events"));
                        send(&tx, next_id, json!({"type": "subscribe_events", "event_type": "state_changed"}));
                    }
                    "pong" if probe_id.is_some() && data.get("id").and_then(Value::as_i64) == probe_id => {
                        probe_id = None;
                        let _ = out.send(ClientEv::Checked);
                    }
                    "ping" => {
                        let id = data.get("id").cloned().unwrap_or(Value::Null);
                        let _ = tx.send(json!({"id": id, "type": "pong"}).to_string());
                    }
                    "event" => {
                        let ident = data.get("id").and_then(Value::as_i64);
                        let Some(event) = data.get("event") else { continue };
                        if ident == push_id {
                            if let Some(cid) = ha::confirm_id(event) {
                                next_id += 1;
                                send(&tx, next_id, json!({"type": "mobile_app/push_notification_confirm", "webhook_id": session.webhook_id, "confirm_id": cid}));
                            }
                            if let Some((title, message)) = ha::notification_text(event) {
                                let image = ha::notification_image(event);
                                let _ = out.send(ClientEv::Notify { title, message, image });
                            }
                        } else if ident == state_id {
                            if let Some(entity) = ha::state_event(event) {
                                let _ = out.send(ClientEv::State(entity));
                            }
                        }
                    }
                    "result" => {
                        let ident = data.get("id").and_then(Value::as_i64);
                        let ok = data.get("success") == Some(&Value::Bool(true));
                        if let Some(id) = ident {
                            if let Some(pos) = pending.iter().position(|(n, _)| *n == id) {
                                let (_, kind) = pending.remove(pos);
                                if !ok {
                                    if kind == "push" { session.webhook_id.clear(); }
                                    let _ = out.send(ClientEv::Connection(32));
                                    writer.abort();
                                    return Loop::Retry { session, immediate: false };
                                }
                                if kind == "states" && ok {
                                    let list = ha::entities_from_states(data.get("result").unwrap_or(&Value::Null));
                                    let _ = out.send(ClientEv::Entities(list));
                                }
                                if pending.is_empty() && !ready {
                                    ready_at=std::time::Instant::now();ready = true;
                                    let _ = out.send(ClientEv::Connection(22));

                                }
                            }
                            if let Some(pos) = service_ids.iter().position(|(n, _)| *n == id) {
                                let (_, entity) = service_ids.remove(pos);
                                if !ok {
                                    let message = data.get("error").and_then(|e| e.get("message")).and_then(Value::as_str).unwrap_or("").to_string();
                                    if message.is_empty() {
                                        let _ = out.send(ClientEv::Status(33));
                                    } else {
                                        let _ = out.send(ClientEv::StatusDetail(119, message));
                                    }
                                }
                                let _ = entity;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

fn send_service(
    tx: &tokio::sync::mpsc::UnboundedSender<String>,
    next_id: &mut i64,
    service_ids: &mut Vec<(i64, String)>,
    out: &tokio::sync::mpsc::UnboundedSender<ClientEv>,
    entity: &str,
    state: &str,
) {
    let Some((domain, service)) = ha::action_for(entity, state) else {
        let _ = out.send(ClientEv::Status(33));
        return;
    };
    *next_id += 1;
    service_ids.push((*next_id, entity.to_string()));
    let body = json!({
        "id": *next_id,
        "type": "call_service",
        "domain": domain,
        "service": service,
        "target": {"entity_id": entity},
    });
    let _ = tx.send(body.to_string());
}

enum RegistrationError {
    Status(u32),
    Http(u16),
}

async fn register(session: &Session) -> Result<String, RegistrationError> {
    use RegistrationError::{Http, Status};
    let url = ha::http_url(&session.url, "/api/mobile_app/registrations");
    if ha::ws_url(&session.url).is_err() {
        return Err(Status(110));
    }
    let client = reqwest::Client::builder()
        .use_rustls_tls()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| Status(114))?;
    let os_version =
        std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_else(|_| "linux".into());
    let body = ha::registration_body(
        &session.device_id,
        &session.device_name,
        env!("CARGO_PKG_VERSION"),
        os_version.trim(),
    );
    let response = client
        .post(url)
        .bearer_auth(&session.token)
        .json(&body)
        .send()
        .await
        .map_err(|error| Status(if error.is_timeout() { 115 } else { 116 }))?;
    let code = response.status().as_u16();
    if code == 401 || code == 403 {
        return Err(Status(27));
    }
    if code != 200 && code != 201 {
        return Err(Http(code));
    }
    let data: Value = response.json().await.map_err(|_| Status(30))?;
    data.get("webhook_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .ok_or(Status(31))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn manual_probe_only_accepts_its_own_pong() {
        tokio::time::timeout(Duration::from_secs(5), probe_connected_socket())
            .await
            .expect("connection probe stalled");
    }

    async fn probe_connected_socket() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let session = Session {
            url: format!("http://{}", listener.local_addr().unwrap()),
            token: "test".into(),
            webhook_id: "registered".into(),
            device_id: "test".into(),
            device_name: "test".into(),
        };
        let (tx, rx) = mpsc::unbounded_channel();
        let (out, mut events) = mpsc::unbounded_channel();
        spawn(rx, out);
        tx.send(ClientCmd::Start(session)).unwrap();
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
        socket
            .send(Message::text(r#"{"type":"auth_ok"}"#))
            .await
            .unwrap();
        for _ in 0..3 {
            let frame = socket.next().await.unwrap().unwrap();
            let req: Value = serde_json::from_str(frame.to_text().unwrap()).unwrap();
            socket
                .send(Message::text(
                    json!({
                        "type":"result", "id":req["id"], "success":true, "result":[]
                    })
                    .to_string(),
                ))
                .await
                .unwrap();
        }
        while !matches!(events.recv().await.unwrap(), ClientEv::Connection(22)) {}
        for _ in 0..2 {
            tx.send(ClientCmd::Check).unwrap();
            let frame = socket.next().await.unwrap().unwrap();
            let ping: Value = serde_json::from_str(frame.to_text().unwrap()).unwrap();
            assert_eq!(ping["type"], "ping");
            socket
                .send(Message::text(r#"{"type":"pong","id":0}"#))
                .await
                .unwrap();
            // The server ping provides a barrier after the unrelated pong.
            socket
                .send(Message::text(r#"{"type":"ping","id":700}"#))
                .await
                .unwrap();
            let response = socket.next().await.unwrap().unwrap();
            let pong: Value = serde_json::from_str(response.to_text().unwrap()).unwrap();
            assert_eq!(pong, json!({"type":"pong","id":700}));
            assert!(events.try_recv().is_err());
            socket
                .send(Message::text(
                    json!({"type":"pong","id":ping["id"]}).to_string(),
                ))
                .await
                .unwrap();
            assert!(matches!(events.recv().await, Some(ClientEv::Checked)));
        }
        socket.close(None).await.unwrap();
        assert!(matches!(
            events.recv().await,
            Some(ClientEv::Connection(24))
        ));
    }

    #[tokio::test]
    async fn connection_waits_for_subscriptions_and_reports_failure_or_disconnect() {
        tokio::time::timeout(Duration::from_secs(5), async {
            for accepted in [false, true] {
                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                let url = format!("http://{}", listener.local_addr().unwrap());
                let (release, wait) = tokio::sync::oneshot::channel();
                let server = tokio::spawn(async move {
                    let (stream, _) = listener.accept().await.unwrap();
                    let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                    socket.send(Message::Text(json!({"type": "auth_ok"}).to_string().into())).await.unwrap();
                    for index in 0..3 {
                        let request = socket.next().await.unwrap().unwrap();
                        let request: Value = serde_json::from_str(request.to_text().unwrap()).unwrap();
                        if index == 2 {
                            wait.await.unwrap();
                            socket.send(Message::Text(json!({"id": request["id"], "type": "result", "success": accepted}).to_string().into())).await.unwrap();
                            if accepted { socket.close(None).await.unwrap(); }
                            break;
                        }
                        socket.send(Message::Text(json!({"id": request["id"], "type": "result", "success": true, "result": []}).to_string().into())).await.unwrap();
                    }
                });
                let (_tx, mut rx) = mpsc::unbounded_channel();
                let (out, mut events) = mpsc::unbounded_channel();
                let worker = tokio::spawn(async move {
                    let session = Session { url, token: "test".into(), webhook_id: "registered".into(), device_id: "test".into(), device_name: "test".into() };
                    run_once(session, &mut rx, &out).await;
                });
                assert!(matches!(events.recv().await.unwrap(), ClientEv::Connection(21)));
                assert!(matches!(events.recv().await.unwrap(), ClientEv::Entities(_)));
                assert!(tokio::time::timeout(Duration::from_millis(50), events.recv()).await.is_err(), "reported connected before subscription confirmation");
                release.send(()).unwrap();
                let expected = if accepted { 22 } else { 32 };
                assert!(matches!(events.recv().await.unwrap(), ClientEv::Connection(id) if id == expected));
                if accepted { assert!(matches!(events.recv().await.unwrap(), ClientEv::Connection(24))); }
                worker.await.unwrap();
                server.await.unwrap();
            }
        }).await.expect("connection status did not settle");
    }

    #[tokio::test]
    async fn rejected_registration_keeps_accepting_settings() {
        use std::io::{Read, Write};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut request = [0; 4096];
            assert!(stream.read(&mut request).unwrap() > 0);
            stream
                .write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .unwrap();
        });
        tokio::time::timeout(Duration::from_secs(5), async {
            let (tx, rx) = mpsc::unbounded_channel();
            let (out, mut events) = mpsc::unbounded_channel();
            spawn(rx, out);
            let mut session = Session {
                url,
                token: "invalid".into(),
                webhook_id: String::new(),
                device_id: "test".into(),
                device_name: "test".into(),
            };
            tx.send(ClientCmd::Start(session.clone())).unwrap();
            while !matches!(events.recv().await.unwrap(), ClientEv::Connection(27)) {}
            session.url = "invalid-address".into();
            session.webhook_id = "registered".into();
            tx.send(ClientCmd::Start(session)).unwrap();
            while !matches!(events.recv().await.unwrap(), ClientEv::Connection(110)) {}
        })
        .await
        .expect("registration rejection stopped the client");
        server.join().unwrap();
    }

    #[tokio::test]
    async fn corrected_credentials_reconnect_after_rejection() {
        tokio::time::timeout(Duration::from_secs(5), async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let server = tokio::spawn(async move {
                for accepted in [false, true] {
                    let (stream, _) = listener.accept().await.unwrap();
                    let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                    socket.send(Message::Text(json!({"type": "auth_required"}).to_string().into())).await.unwrap();
                    let auth = socket.next().await.unwrap().unwrap();
                    let auth: Value = serde_json::from_str(auth.to_text().unwrap()).unwrap();
                    assert_eq!(auth["access_token"], if accepted { "corrected" } else { "invalid" });
                    let kind = if accepted { "auth_ok" } else { "auth_invalid" };
                    socket.send(Message::Text(json!({"type": kind}).to_string().into())).await.unwrap();
                    if accepted {
                        for _ in 0..3 {
                            let request = socket.next().await.unwrap().unwrap();
                            let request: Value = serde_json::from_str(request.to_text().unwrap()).unwrap();
                            socket.send(Message::Text(json!({"id": request["id"], "type": "result", "success": true, "result": []}).to_string().into())).await.unwrap();
                        }
                    }
                }
            });
            let (tx, rx) = mpsc::unbounded_channel();
            let (out, mut events) = mpsc::unbounded_channel();
            spawn(rx, out);
            let mut session = Session { url, token: "invalid".into(), webhook_id: "registered".into(), device_id: "test".into(), device_name: "test".into() };
            tx.send(ClientCmd::Start(session.clone())).unwrap();
            loop {
                if matches!(events.recv().await.unwrap(), ClientEv::Connection(27)) {
                    break;
                }
            }
            session.token = "corrected".into();
            tx.send(ClientCmd::Start(session)).unwrap();
            loop {
                if matches!(events.recv().await.unwrap(), ClientEv::Connection(22)) {
                    break;
                }
            }
            server.await.unwrap();
            drop(tx);
        }).await.expect("client stopped accepting connection settings");
    }
    #[tokio::test]
    async fn stale_commands_never_cross_the_ready_boundary() {
        tokio::time::timeout(Duration::from_secs(8),async{
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url=format!("http://{}",listener.local_addr().unwrap());
        let (tx,rx)=mpsc::unbounded_channel();
        let (out,mut events)=mpsc::unbounded_channel();
        spawn(rx,out);
        let session=Session{url,token:"fixture".into(),device_id:"local".into(),device_name:"test".into(),webhook_id:"registered".into()};
        let press=|entity:&str,pressed|ClientCmd::Call{entity:entity.into(),state:"off".into(),pressed};
        let stale=std::time::Instant::now();
        for round in 0..2 {
            tx.send(ClientCmd::Start(session.clone())).unwrap();
            let (stream,_)=listener.accept().await.unwrap();
            let mut socket=tokio_tungstenite::accept_async(stream).await.unwrap();
            assert!(matches!(events.recv().await,Some(ClientEv::Connection(21))));
            tx.send(press("switch.before",std::time::Instant::now())).unwrap();
            socket.send(Message::text(json!({"type":"auth_ok"}).to_string())).await.unwrap();
            for _ in 0..3{
                let msg=socket.next().await.unwrap().unwrap();
                let req:Value=serde_json::from_str(msg.to_text().unwrap()).unwrap();
                socket.send(Message::text(json!({"type":"result","id":req["id"],"success":true,"result":[]}).to_string())).await.unwrap();
            }
            assert!(matches!(events.recv().await,Some(ClientEv::Entities(_))));
            assert!(matches!(events.recv().await,Some(ClientEv::Connection(22))));
            tx.send(press("switch.delayed",stale)).unwrap();
            tx.send(press("switch.fresh",std::time::Instant::now())).unwrap();
            let msg=socket.next().await.unwrap().unwrap();
            let call:Value=serde_json::from_str(msg.to_text().unwrap()).unwrap();
            assert_eq!(call["target"]["entity_id"],"switch.fresh");
            socket.send(Message::text(json!({"type":"event","id":1,"event":{"title":"Door","message":"Opened","data":{"image":"/api/preview"}}}).to_string())).await.unwrap();
            assert!(matches!(events.recv().await,Some(ClientEv::Notify{image:Some(path),..}) if path=="/api/preview"));
            socket.close(None).await.unwrap();
            assert!(matches!(events.recv().await,Some(ClientEv::Connection(24))));
            if round==0 {tx.send(press("switch.offline",std::time::Instant::now())).unwrap();}
        }
        }).await.unwrap();
    }
}
