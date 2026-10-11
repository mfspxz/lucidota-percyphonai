//! percy-mcp — minimal stdio JSON-RPC 2.0 tool server.
//!
//! Line-delimited JSON-RPC 2.0 on stdin/stdout. Methods:
//!   initialize                      → server info
//!   tools/list                      → tool manifest
//!   tools/call {name, arguments}    → dispatch
//!
//! Tools (ALL wired to the real percyphonai engine — the mined
//! pt-percyphon-mcp had stub handlers; this one actually works):
//!   percyphon_generate    {seed_phrase, env, index}          → persona JSON
//!   percyphon_hydrate     {vuuid}                            → hydrated persona
//!   percyphon_fingerprint {vuuid}                            → fingerprint JSON
//!   percyphon_wear        {base_vuuid, source_vuuid, component} → composite JSON
//!   percyphon_lane_mask   {lane}                             → 16-byte hex mask
//!
//! Store path: argv `--db <path>` or PERCYPHON_DB env (default ./percyphon.redb).
//! The seed phrase is NEVER persisted — it arrives per-call in arguments.
//!
//! RECONSTRUCTION (2026-10-08): new in this rebuild (gap closure #3).

use percyphonai::{
    ComponentType, Epigenome, Fingerprint, KronenbergEngine, PersonaGenerator, PersonaStore,
};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;

struct Server {
    store: PersonaStore,
}

impl Server {
    fn new(db: PathBuf) -> anyhow::Result<Self> {
        Ok(Self {
            store: PersonaStore::open(db)?,
        })
    }

    fn tool_manifest() -> Value {
        json!([
            {"name":"percyphon_generate","description":"Generate a deterministic persona (seed_phrase, env, index)",
             "inputSchema":{"type":"object","properties":{"seed_phrase":{"type":"string"},"env":{"type":"string"},"index":{"type":"integer"}},"required":["seed_phrase","env","index"]}},
            {"name":"percyphon_hydrate","description":"Hydrate a stored persona by vuuid (refuses archived)",
             "inputSchema":{"type":"object","properties":{"vuuid":{"type":"string"}},"required":["vuuid"]}},
            {"name":"percyphon_fingerprint","description":"Derive the coherent browser fingerprint for a persona",
             "inputSchema":{"type":"object","properties":{"vuuid":{"type":"string"}},"required":["vuuid"]}},
            {"name":"percyphon_wear","description":"Kronenberg wear: overlay a component from a source persona",
             "inputSchema":{"type":"object","properties":{"base_vuuid":{"type":"string"},"source_vuuid":{"type":"string"},"component":{"type":"string","enum":["FACE","VOICE","WORDS","STYLE","HANDS","MIND"]}},"required":["base_vuuid","source_vuuid","component"]}},
            {"name":"percyphon_lane_mask","description":"Epigenome lane mask for chameleon dispatch",
             "inputSchema":{"type":"object","properties":{"lane":{"type":"string"}},"required":["lane"]}}
        ])
    }

    fn call_tool(&self, name: &str, args: &Value) -> Result<Value, String> {
        let s = |k: &str| {
            args.get(k)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string()
        };
        match name {
            "percyphon_generate" => {
                let index: u32 = args
                    .get("index")
                    .and_then(|v| v.as_u64())
                    .ok_or("index required")? as u32;
                let gen = PersonaGenerator::new(&s("seed_phrase"), &s("env"));
                Ok(serde_json::to_value(gen.generate(index)).map_err(|e| e.to_string())?)
            }
            "percyphon_hydrate" => {
                let vuuid = s("vuuid");
                match self.store.hydrate(&vuuid).map_err(|e| e.to_string())? {
                    Some(p) => Ok(serde_json::to_value(p).map_err(|e| e.to_string())?),
                    None => Err(format!("persona {vuuid} not found")),
                }
            }
            "percyphon_fingerprint" => {
                let vuuid = s("vuuid");
                match self.store.hydrate(&vuuid).map_err(|e| e.to_string())? {
                    Some(p) => Ok(serde_json::to_value(Fingerprint::from_persona(&p))
                        .map_err(|e| e.to_string())?),
                    None => Err(format!("persona {vuuid} not found")),
                }
            }
            "percyphon_wear" => {
                let base = self
                    .store
                    .hydrate(&s("base_vuuid"))
                    .map_err(|e| e.to_string())?
                    .ok_or("base persona not found")?;
                let source = self
                    .store
                    .hydrate(&s("source_vuuid"))
                    .map_err(|e| e.to_string())?
                    .ok_or("source persona not found")?;
                let comp = ComponentType::parse(&s("component")).ok_or("unknown component")?;
                let composite = KronenbergEngine::wear(&base, &[(&source, comp)]);
                Ok(serde_json::to_value(composite).map_err(|e| e.to_string())?)
            }
            "percyphon_lane_mask" => {
                let mask = Epigenome::lane_mask(&s("lane"));
                Ok(json!({"lane": s("lane"), "mask_hex": hex::encode(mask)}))
            }
            _ => Err(format!("unknown tool: {name}")),
        }
    }

    /// Handle one JSON-RPC 2.0 request line; returns the response line.
    /// Pure function — unit-testable without stdio.
    fn handle(&self, line: &str) -> String {
        let req: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => return Self::err(Value::Null, -32700, "parse error"),
        };
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let method = req.get("method").and_then(|v| v.as_str()).unwrap_or("");
        match method {
            "initialize" => Self::ok(
                id,
                json!({"server":"percy-mcp","version":"0.1.0","protocol":"jsonrpc-2.0"}),
            ),
            "tools/list" => Self::ok(id, json!({"tools": Self::tool_manifest()})),
            "tools/call" => {
                let params = req.get("params").cloned().unwrap_or(Value::Null);
                let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(json!({}));
                match self.call_tool(name, &args) {
                    Ok(result) => Self::ok(id, result),
                    Err(e) => Self::err(id, -32602, &e),
                }
            }
            _ => Self::err(id, -32601, "method not found"),
        }
    }

    fn ok(id: Value, result: Value) -> String {
        json!({"jsonrpc":"2.0","id":id,"result":result}).to_string()
    }

    fn err(id: Value, code: i32, msg: &str) -> String {
        json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":msg}}).to_string()
    }
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let db: PathBuf = args
        .windows(2)
        .find(|w| w[0] == "--db")
        .map(|w| w[1].clone())
        .or_else(|| std::env::var("PERCYPHON_DB").ok())
        .unwrap_or_else(|| "percyphon.redb".to_string())
        .into();
    let server = Server::new(db)?;
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let resp = server.handle(&line);
        writeln!(stdout, "{resp}")?;
        stdout.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    // TEST-CLASS: PROPERTY (R-7). Invariants stated without implementation terms (determinism, roundtrips, refusal/acceptance behavior). Not golden snapshots: a failure means the invariant broke, not that output drifted. Never rewrite an expectation to match a behavior change without adversarial sign-off.
    use super::*;

    fn test_server() -> (Server, PathBuf) {
        let mut p = std::env::temp_dir();
        p.push(format!("percy_mcp_test_{}.redb", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let s = Server::new(p.clone()).unwrap();
        (s, p)
    }

    fn req(method: &str, params: Value) -> String {
        json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}).to_string()
    }

    #[test]
    fn initialize_and_list() {
        let (s, p) = test_server();
        let r: Value = serde_json::from_str(&s.handle(&req("initialize", json!({})))).unwrap();
        assert_eq!(r["result"]["server"], "percy-mcp");
        let r: Value = serde_json::from_str(&s.handle(&req("tools/list", json!({})))).unwrap();
        assert_eq!(r["result"]["tools"].as_array().unwrap().len(), 5);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn generate_tool_returns_real_persona() {
        let (s, p) = test_server();
        let r: Value = serde_json::from_str(&s.handle(&req(
            "tools/call",
            json!({"name":"percyphon_generate","arguments":{"seed_phrase":"s","env":"e","index":3}}),
        )))
        .unwrap();
        assert!(r["result"]["vuuid"].as_str().unwrap().starts_with("0x"));
        assert_eq!(r["result"]["slots"].as_array().unwrap().len(), 128);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn hydrate_tool_refuses_unknown() {
        let (s, p) = test_server();
        let r: Value = serde_json::from_str(&s.handle(&req(
            "tools/call",
            json!({"name":"percyphon_hydrate","arguments":{"vuuid":"0xnope"}}),
        )))
        .unwrap();
        assert!(r["error"]["message"]
            .as_str()
            .unwrap()
            .contains("not found"));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn hydrate_and_fingerprint_roundtrip() {
        let (s, p) = test_server();
        // persist via the store, then hydrate + fingerprint through the tools
        let gen = PersonaGenerator::new("s", "e");
        let persona = gen.generate(9);
        let vuuid = persona.vuuid.clone();
        s.store.persist(persona, &Epigenome::all_active()).unwrap();

        let r: Value = serde_json::from_str(&s.handle(&req(
            "tools/call",
            json!({"name":"percyphon_hydrate","arguments":{"vuuid":vuuid}}),
        )))
        .unwrap();
        assert_eq!(r["result"]["vuuid"], vuuid);

        let r: Value = serde_json::from_str(&s.handle(&req(
            "tools/call",
            json!({"name":"percyphon_fingerprint","arguments":{"vuuid":vuuid}}),
        )))
        .unwrap();
        assert_eq!(r["result"]["source_vuuid"], vuuid);
        assert!(!r["result"]["user_agent"].as_str().unwrap().is_empty());
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn wear_and_lane_mask_tools() {
        let (s, p) = test_server();
        let gen = PersonaGenerator::new("s", "e");
        let b = gen.generate(1);
        let src = gen.generate(2);
        let (bv, sv) = (b.vuuid.clone(), src.vuuid.clone());
        s.store.persist(b, &Epigenome::all_active()).unwrap();
        s.store.persist(src, &Epigenome::all_active()).unwrap();

        let r: Value = serde_json::from_str(&s.handle(&req(
            "tools/call",
            json!({"name":"percyphon_wear","arguments":{"base_vuuid":bv,"source_vuuid":sv,"component":"FACE"}}),
        )))
        .unwrap();
        assert_eq!(r["result"]["links"][0]["component_type"], "FACE");

        let r: Value = serde_json::from_str(&s.handle(&req(
            "tools/call",
            json!({"name":"percyphon_lane_mask","arguments":{"lane":"LORA"}}),
        )))
        .unwrap();
        assert_eq!(r["result"]["mask_hex"].as_str().unwrap().len(), 32);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn unknown_tool_and_method_are_errors() {
        let (s, p) = test_server();
        let r: Value = serde_json::from_str(
            &s.handle(&req("tools/call", json!({"name":"nope","arguments":{}}))),
        )
        .unwrap();
        assert_eq!(r["error"]["code"], -32602);
        let r: Value = serde_json::from_str(&s.handle(&req("bogus", json!({})))).unwrap();
        assert_eq!(r["error"]["code"], -32601);
        let _ = std::fs::remove_file(&p);
    }
}
