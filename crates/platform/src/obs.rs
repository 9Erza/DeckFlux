//! A small client for obs-websocket 5, built into OBS Studio since version 28.
//! One short connection per press keeps nothing to reconnect.
//! Protocol: <https://github.com/obsproject/obs-websocket>.

use std::{
    net::{Ipv4Addr, SocketAddr, TcpStream},
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use deckflux_core::{Obs, ObsServer};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tungstenite::{Message, WebSocket};

use crate::ExecuteError;

const TIMEOUT: Duration = Duration::from_secs(3);

/// The proof of the password that OBS asks for.
fn authentication(password: &str, salt: &str, challenge: &str) -> String {
    let hash = |text: String| STANDARD.encode(Sha256::digest(text));
    hash(hash(format!("{password}{salt}")) + challenge)
}

struct Client(WebSocket<TcpStream>);

impl Client {
    fn connect(server: &ObsServer) -> Result<Self, ExecuteError> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, server.port));
        let stream =
            TcpStream::connect_timeout(&address, TIMEOUT).map_err(|_| "error.obsUnreachable")?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        let url = format!("ws://{address}");
        let (socket, _) = tungstenite::client(url, stream).map_err(|_| "error.obsUnreachable")?;
        let mut client = Self(socket);

        let hello = client.receive(0)?;
        let mut identify = json!({ "rpcVersion": 1, "eventSubscriptions": 0 });
        let ask = &hello["authentication"];
        if let (Some(salt), Some(challenge)) = (ask["salt"].as_str(), ask["challenge"].as_str()) {
            identify["authentication"] = authentication(&server.password, salt, challenge).into();
        }
        client.send(1, identify)?;
        // OBS closes the connection when the password is wrong.
        client.receive(2).map_err(|_| "error.obsPassword")?;
        Ok(client)
    }

    fn send(&mut self, op: u8, data: Value) -> Result<(), ExecuteError> {
        let message = json!({ "op": op, "d": data }).to_string();
        Ok(self.0.send(Message::text(message))?)
    }

    /// The data of the next message with this operation code.
    fn receive(&mut self, op: u8) -> Result<Value, ExecuteError> {
        loop {
            if let Message::Text(text) = self.0.read()? {
                let mut message: Value = serde_json::from_str(&text)?;
                if message["op"] == op {
                    return Ok(message["d"].take());
                }
            }
        }
    }

    fn request(&mut self, kind: &str, data: Value) -> Result<Value, ExecuteError> {
        self.send(6, json!({ "requestType": kind, "requestId": kind, "requestData": data }))?;
        let mut response = self.receive(7)?;
        let status = &response["requestStatus"];
        if status["result"] != true {
            let reason = status["comment"].as_str().unwrap_or(kind);
            return Err(format!("error.obsRefused|{reason}").into());
        }
        Ok(response["responseData"].take())
    }
}

pub fn obs(server: &ObsServer, command: Obs, name: &str) -> Result<(), ExecuteError> {
    let (kind, data) = match command {
        Obs::Scene => ("SetCurrentProgramScene", json!({ "sceneName": name })),
        Obs::Record => ("ToggleRecord", json!({})),
        Obs::Stream => ("ToggleStream", json!({})),
        Obs::Mute => ("ToggleInputMute", json!({ "inputName": name })),
        Obs::VirtualCamera => ("ToggleVirtualCam", json!({})),
        Obs::SaveReplay => ("SaveReplayBuffer", json!({})),
        Obs::PauseRecording => ("ToggleRecordPause", json!({})),
        Obs::StudioTransition => ("TriggerStudioModeTransition", json!({})),
        Obs::Source => return toggle_source(&mut Client::connect(server)?, name),
    };
    Client::connect(server)?.request(kind, data)?;
    Ok(())
}

/// Shows the source if it is hidden in the current scene, else hides it.
fn toggle_source(client: &mut Client, name: &str) -> Result<(), ExecuteError> {
    let scene = client.request("GetCurrentProgramScene", json!({}))?;
    let scene = scene["currentProgramSceneName"].clone();
    let item = json!({ "sceneName": scene, "sourceName": name });
    let id = client.request("GetSceneItemId", item)?["sceneItemId"].clone();
    let item = json!({ "sceneName": scene, "sceneItemId": id });
    let shown = client.request("GetSceneItemEnabled", item)?["sceneItemEnabled"] == true;
    let change = json!({ "sceneName": scene, "sceneItemId": id, "sceneItemEnabled": !shown });
    client.request("SetSceneItemEnabled", change)?;
    Ok(())
}

/// Scene and input names, for the editor's lists.
pub fn obs_lists(server: &ObsServer) -> Result<(Vec<String>, Vec<String>), ExecuteError> {
    let mut client = Client::connect(server)?;
    let names = |list: &Value, key: &str| {
        let items = list.as_array().into_iter().flatten();
        items.filter_map(|item| item[key].as_str().map(String::from)).collect::<Vec<_>>()
    };
    let mut scenes = names(&client.request("GetSceneList", json!({}))?["scenes"], "sceneName");
    // OBS lists them from the bottom of its own list up.
    scenes.reverse();
    let inputs = names(&client.request("GetInputList", json!({}))?["inputs"], "inputName");
    Ok((scenes, inputs))
}

#[cfg(test)]
mod tests {
    use std::{net::TcpListener, thread};

    use super::*;

    const SALT: &str = "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=";
    const CHALLENGE: &str = "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY=";

    #[test]
    fn signs_the_challenge() {
        // Computed independently from the protocol's description.
        assert_eq!(
            authentication("supersecretpassword", SALT, CHALLENGE),
            "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4="
        );
    }

    /// A stand-in for OBS that takes one connection and reports what it was asked.
    #[test]
    fn identifies_and_sends_a_request() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let mut socket = Client(tungstenite::accept(listener.accept().unwrap().0).unwrap());
            let ask = json!({ "salt": SALT, "challenge": CHALLENGE });
            socket.send(0, json!({ "rpcVersion": 1, "authentication": ask })).unwrap();
            let identify = socket.receive(1).unwrap();
            socket.send(2, json!({ "negotiatedRpcVersion": 1 })).unwrap();
            let request = socket.receive(6).unwrap();
            let status = json!({ "result": false, "comment": "no such scene" });
            socket.send(7, json!({ "requestStatus": status })).unwrap();
            (identify, request)
        });
        let settings = ObsServer { port, password: "supersecretpassword".into() };
        let error = obs(&settings, Obs::Scene, "Game").unwrap_err();
        assert_eq!(error.to_string(), "error.obsRefused|no such scene");
        let (identify, request) = server.join().unwrap();
        assert_eq!(
            identify["authentication"],
            authentication("supersecretpassword", SALT, CHALLENGE)
        );
        assert_eq!(request["requestType"], "SetCurrentProgramScene");
        assert_eq!(request["requestData"]["sceneName"], "Game");
    }
}
