use serde_json::{json, Value};
use shinian::{agent, library::Settings, Result, INVALID};
use std::io::{self, BufRead, Write};

fn mcp_tools() -> Value {
    json!([
        {
            "name": "capture",
            "description": "Save a new thought, note, or side-question to Shinian inbox (requires write permission in Shinian settings).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "request_id": { "type": "string", "description": "Unique idempotency key for this capture request" },
                    "content": { "type": "string", "description": "Main text or Markdown content to save" },
                    "format": { "type": "string", "enum": ["text", "markdown"] },
                    "source": {
                        "type": "object",
                        "properties": {
                            "app": { "type": "string" },
                            "url": { "type": "string" }
                        }
                    },
                    "context": {
                        "type": "object",
                        "properties": {
                            "project": { "type": "string" },
                            "session_ref": { "type": "string" },
                            "location": { "type": "string" },
                            "evidence": { "type": "string" }
                        }
                    }
                },
                "required": ["request_id", "content"]
            }
        },
        {
            "name": "list_inbox",
            "description": "List unorganized inbox items from Shinian (requires read permission).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100 },
                    "cursor": { "type": "string" }
                }
            }
        },
        {
            "name": "search",
            "description": "Search all non-deleted items in Shinian including archived records (requires read permission).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Search keywords separated by whitespace" },
                    "filters": {
                        "type": "object",
                        "properties": {
                            "status": { "type": "string" },
                            "source": { "type": "string" },
                            "type": { "type": "string" },
                            "tag": { "type": "string" },
                            "project": { "type": "string" }
                        }
                    },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100 },
                    "cursor": { "type": "string" }
                },
                "required": ["query"]
            }
        },
        {
            "name": "get_item",
            "description": "Get full content and metadata of a single Shinian item by ID (requires read permission).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Item ID" }
                },
                "required": ["id"]
            }
        }
    ])
}

fn run_mcp() {
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    for line in stdin.lock().lines() {
        let Ok(raw) = line else { break };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(_) => {
                let err = json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}});
                let _ = writeln!(stdout, "{err}");
                let _ = stdout.flush();
                continue;
            }
        };
        let id = req.get("id").cloned();
        let method = req["method"].as_str().unwrap_or("");
        if id.is_none() {
            // JSON-RPC notification (e.g. notifications/initialized) requires no response
            continue;
        }
        let id = id.unwrap();
        let resp = match method {
            "initialize" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "shinian", "version": env!("CARGO_PKG_VERSION") }
                }
            }),
            "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
            "tools/list" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "tools": mcp_tools() }
            }),
            "tools/call" => {
                let name = req["params"]["name"].as_str().unwrap_or("");
                let args = req["params"].get("arguments").cloned().unwrap_or_else(|| json!({}));
                let call_res = Settings::load().and_then(|cfg| agent(&cfg, name, args));
                match call_res {
                    Ok(val) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [{ "type": "text", "text": val.to_string() }],
                            "isError": false
                        }
                    }),
                    Err(code) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [{ "type": "text", "text": json!({"ok":false,"code":code,"retryable":code=="BUSY"}).to_string() }],
                            "isError": true
                        }
                    }),
                }
            }
            _ => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("Method not found: {method}") }
            }),
        };
        let _ = writeln!(stdout, "{resp}");
        let _ = stdout.flush();
    }
}

fn run() -> Result<Value> {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() != 2 {
        return Err(INVALID);
    }
    let input = serde_json::from_reader(std::io::stdin()).map_err(|_| INVALID)?;
    agent(&Settings::load()?, args[1].to_str().ok_or(INVALID)?, input)
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        run_mcp();
        return;
    }
    match run() {
        Ok(v) => println!("{v}"),
        Err(code) => {
            println!(
                "{}",
                json!({"ok":false,"code":code,"retryable":code=="BUSY"})
            );
            std::process::exit(1)
        }
    }
}
