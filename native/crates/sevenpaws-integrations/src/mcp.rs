use std::{
    io::{self, BufRead, Write},
    path::Path,
};

use serde_json::{Value, json};
use sevenpaws_config::{
    self as config,
    cats::{self, CustomCat},
};

const BUILTIN_NAMES: [&str; 13] = [
    "奶牛猫",
    "橘猫",
    "狸花猫",
    "三花猫",
    "暹罗猫",
    "黑猫",
    "白猫",
    "蓝灰猫",
    "灰白猫",
    "橘白猫",
    "玳瑁猫",
    "奶油猫",
    "银渐层",
];

fn tools() -> Value {
    json!([
        {"name":"list_cats", "description":"List built-in and custom 7paws desktop-pet cats and show which one is active.",
         "inputSchema":{"type":"object","properties":{},"additionalProperties":false}},
        {"name":"get_cat_schema", "description":"Get the colour slots, four patterns, marking coordinates, templates and example. Read this before creating a cat.",
         "inputSchema":{"type":"object","properties":{},"additionalProperties":false}},
        {"name":"upsert_cat", "description":"Create or replace a named custom cat from a photo or description. The running pet hot-reloads within about a second.",
         "inputSchema":{"type":"object","required":["cat"],"properties":{
             "cat":{"type":"object","required":["id","fur"],"properties":{
                 "id":{"type":"string","description":"Unique lowercase slug, e.g. my-orange-tabby"},
                 "name":{"type":"string","description":"Display name, up to 16 characters"},
                 "fur":{"type":"string","description":"Main coat hex, e.g. #e9973f"},
                 "patch":{"type":"string","description":"Second colour: bicolor patches, tabby belly, calico patch A"},
                 "accent":{"type":"string","description":"Calico patch B and tail"},
                 "eye":{"type":"string","description":"Iris hex"},
                 "eye2":{"type":"string","description":"Second iris hex; defaults to eye"},
                 "pattern":{"type":"string","enum":["solid","bicolor","tabby","calico"]},
                 "spots":{"type":"array","maxItems":24,"description":"Head/body ellipse markings. See get_cat_schema.","items":{
                     "type":"object","required":["part","x","y","rx","ry","color"],"properties":{
                         "part":{"type":"string","enum":["head","body"]},
                         "x":{"type":"number","minimum":0,"maximum":1},
                         "y":{"type":"number","minimum":0,"maximum":1},
                         "rx":{"type":"number","minimum":0.005,"maximum":0.6},
                         "ry":{"type":"number","minimum":0.005,"maximum":0.6},
                         "rotation":{"type":"number","description":"Degrees, default 0"},
                         "color":{"type":"string"},
                         "opacity":{"type":"number","minimum":0,"maximum":1,"default":1}
                     }
                 }}
             }},
             "activate":{"type":"boolean","default":true}
         }}},
        {"name":"switch_cat", "description":"Switch to a built-in or custom cat id.",
         "inputSchema":{"type":"object","required":["id"],"properties":{"id":{"type":"string"}}}},
        {"name":"delete_cat", "description":"Delete a custom cat by id. Built-ins cannot be deleted; an active deleted cat falls back to tuxedo.",
         "inputSchema":{"type":"object","required":["id"],"properties":{"id":{"type":"string"}}}}
    ])
}

fn schema() -> Value {
    json!({
        "description":"7paws custom cat schema. Pass a cat object to upsert_cat. Colours, a pattern and spots customize the stylized 3D pet.",
        "colours":{
            "fur":"Main coat. Outline, whiskers and closed-eye colour are derived automatically.",
            "patch":"bicolor: bib and socks; tabby: belly/muzzle tone; calico: first patch colour.",
            "accent":"Calico second patch colour and tail.",
            "eye":"First iris colour.", "eye2":"Optional second iris for heterochromia; defaults to eye."
        },
        "patterns":{
            "solid":"One colour; patch is ignored.",
            "bicolor":"Fur base with patch-coloured bib, muzzle and paws.",
            "tabby":"Fur base with darker derived stripes and a patch-coloured belly.",
            "calico":"Fur base with patch/accent blobs on body and head; tail takes accent."
        },
        "spots":{
            "note":"Up to 24 ordered ellipse markings on head/body. Paws, legs and tail do not support spots.",
            "coordinates":{
                "part":"head or body",
                "x":"Texture u, 0..1. 0.25 front/face/chest, 0.75 back. Wraps horizontally.",
                "y":"Texture v, 0 bottom, 1 top.",
                "rx":"Horizontal radius, 0.005..0.6", "ry":"Vertical radius, 0.005..0.6",
                "rotation":"Degrees", "color":"#RRGGBB", "opacity":"0..1, default 1"
            },
            "templates":[
                {"part":"head","x":0.25,"y":0.74,"rx":0.045,"ry":0.09,"rotation":0,"color":"#b85d19","opacity":0.9,"hint":"Forehead stripe / M marking centre"},
                {"part":"head","x":0.125,"y":0.58,"rx":0.07,"ry":0.09,"rotation":0,"color":"#3c3634","opacity":1,"hint":"Left-eye patch"},
                {"part":"head","x":0.375,"y":0.58,"rx":0.07,"ry":0.09,"rotation":0,"color":"#3c3634","opacity":1,"hint":"Right-eye patch"},
                {"part":"body","x":0.25,"y":0.42,"rx":0.11,"ry":0.16,"rotation":0,"color":"#f8f6ef","opacity":1,"hint":"Chest bib"},
                {"part":"body","x":0.75,"y":0.55,"rx":0.15,"ry":0.2,"rotation":0,"color":"#c26a1f","opacity":1,"hint":"Back patch"}
            ],
            "tuning":"Coordinates are approximate. Ask the user how the markings look, then nudge x/y/rx/ry."
        },
        "example":{
            "id":"my-orange-tabby","name":"我家大橘","fur":"#e9973f","patch":"#fbe8c9","accent":"#c26a1f","eye":"#5c8a3a","pattern":"tabby",
            "spots":[
                {"part":"head","x":0.25,"y":0.74,"rx":0.045,"ry":0.09,"rotation":0,"color":"#b85d19","opacity":0.9},
                {"part":"body","x":0.25,"y":0.42,"rx":0.11,"ry":0.16,"rotation":0,"color":"#f8f6ef","opacity":1}
            ]
        },
        "workflow":"Read the user's cat photo, pick fur/patch/accent/eye colours, choose a pattern, add signature spots, then upsert_cat with activate: true. Changes also apply at next launch."
    })
}

fn text(payload: Value) -> Value {
    json!({"content":[{"type":"text","text":serde_json::to_string_pretty(&payload).unwrap()}],"isError":false})
}

fn error(message: impl ToString) -> Value {
    json!({"content":[{"type":"text","text":message.to_string()}],"isError":true})
}

fn execute(path: &Path, name: &str, args: &Value) -> io::Result<Value> {
    match name {
        "get_cat_schema" => Ok(schema()),
        "list_cats" => {
            let custom = cats::load(path)?;
            let mut settings = match config::try_load(path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => config::AppSettings::default(),
                other => other?,
            };
            cats::resolve(&mut settings, &custom);
            let builtin: Vec<_> = config::COAT_IDS
                .into_iter()
                .zip(BUILTIN_NAMES)
                .map(|(id, name)| json!({"id":id,"name":name}))
                .collect();
            Ok(
                json!({"activeCatId":settings.coat,"storagePath":cats::path(path),"builtin":builtin,"custom":custom}),
            )
        }
        "upsert_cat" => {
            let value = args
                .get("cat")
                .ok_or_else(|| invalid("Missing required 'cat' object argument."))?;
            if !value.is_object() {
                return Err(invalid("Invalid cat JSON: expected an object."));
            }
            let cat: CustomCat = serde_json::from_value(value.clone())
                .map_err(|e| invalid(format!("Invalid cat JSON: {e}")))?;
            let activate = args
                .get("activate")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let saved = cats::upsert(path, cat, activate)?;
            Ok(json!({"status":"saved","activated":activate,"cat":saved}))
        }
        "switch_cat" => {
            let id = id_arg(args)?;
            let settings = cats::select(path, &id)?;
            Ok(json!({"status":"switched","activeCatId":settings.coat}))
        }
        "delete_cat" => {
            let id = id_arg(args)?;
            let settings = cats::delete(path, &id)?;
            Ok(json!({"status":"deleted","id":id,"activeCatId":settings.coat}))
        }
        _ => Err(invalid(format!("Unknown tool: {name}"))),
    }
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

fn id_arg(args: &Value) -> io::Result<String> {
    let id = args
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("Missing required 'id' string argument."))?;
    let id = id.trim();
    if id.is_empty()
        || id.len() > 32
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    {
        return Err(invalid(
            "'id' must be a non-empty cat slug of up to 32 characters.",
        ));
    }
    Ok(id.to_ascii_lowercase())
}

fn dispatch(path: &Path, request: &Value) -> Option<Value> {
    let id = request.get("id")?.clone();
    let method = request.get("method").and_then(Value::as_str).unwrap_or("");
    if method.starts_with("notifications/") {
        return None;
    }
    let params = request.get("params").cloned().unwrap_or_else(|| json!({}));
    let result = match method {
        "initialize" => {
            let version = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("2024-11-05");
            let version = match version {
                "2025-06-18" | "2025-03-26" | "2024-11-05" => version,
                _ => "2024-11-05",
            };
            json!({"protocolVersion":version,"capabilities":{"tools":{"listChanged":false}},
                "serverInfo":{"name":"7paws","version":env!("CARGO_PKG_VERSION")},
                "instructions":"Read get_cat_schema first, then upsert_cat with activate: true. The pet picks up changes within about a second."})
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools":tools()}),
        "tools/call" => match config::try_load(path) {
            Ok(s) if !s.mcp_enabled => error(
                "7paws MCP is disabled in the app settings. Ask the user to enable 'Allow AI access (MCP)' and retry.",
            ),
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                error(format!("Cannot read MCP permission from settings: {e}"))
            }
            _ => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                match execute(path, name, &args) {
                    Ok(value) => text(value),
                    Err(e) => error(e),
                }
            }
        },
        _ => {
            return Some(
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":format!("Method not found: {method}")}}),
            );
        }
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

fn serve(path: &Path, input: impl BufRead, mut output: impl Write) -> io::Result<()> {
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Value>(&line) {
            Ok(request) => dispatch(path, &request),
            Err(e) => Some(
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":format!("Parse error: {e}")}}),
            ),
        };
        if let Some(response) = response {
            writeln!(output, "{response}")?;
            output.flush()?;
        }
    }
    Ok(())
}

pub fn run_stdio(settings_path: &Path) -> io::Result<()> {
    serve(settings_path, io::stdin().lock(), io::stdout().lock())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(path: &Path, name: &str, args: Value) -> Value {
        dispatch(
            path,
            &json!({"id":1,"method":"tools/call","params":{"name":name,"arguments":args}}),
        )
        .unwrap()["result"]
            .clone()
    }

    #[test]
    fn handshake_discovery_notifications_and_permission_are_independent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        config::update(&path, |s| s.mcp_enabled = false).unwrap();
        let init = dispatch(
            &path,
            &json!({"id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),
        )
        .unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
        let list = dispatch(&path, &json!({"id":2,"method":"tools/list"})).unwrap();
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 5);
        assert!(dispatch(&path, &json!({"method":"notifications/initialized"})).is_none());
        assert_eq!(call(&path, "get_cat_schema", json!({}))["isError"], true);
        config::update(&path, |s| s.mcp_enabled = true).unwrap();
        assert_eq!(call(&path, "get_cat_schema", json!({}))["isError"], false);
        std::fs::write(&path, "{").unwrap();
        assert_eq!(
            call(&path, "upsert_cat", json!({"cat":{}}))["isError"],
            true
        );
        assert!(!cats::path(&path).exists());
    }

    #[test]
    fn tool_crud_supports_live_edits_and_preserves_unrelated_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        config::update(&path, |s| {
            s.reminder_enabled = true;
            s.x = Some(-500);
        })
        .unwrap();
        let a = json!({"cat":{"id":"my-cat","fur":"#abcdef","eye":"#112233","eye2":"#445566"}});
        assert_eq!(call(&path, "upsert_cat", a.clone())["isError"], false);
        assert_eq!(cats::load(&path).unwrap()[0].eye2, "#445566");
        assert_eq!(call(&path, "upsert_cat", a)["isError"], false);
        assert_eq!(cats::load(&path).unwrap().len(), 1);
        assert_eq!(
            call(&path, "switch_cat", json!({"id":"my-cat"}))["isError"],
            false
        );
        assert_eq!(
            call(&path, "delete_cat", json!({"id":"tuxedo"}))["isError"],
            true
        );
        for id in ["", "不存在", "../my-cat", "my-cat;other"] {
            assert_eq!(call(&path, "delete_cat", json!({"id":id}))["isError"], true);
            assert_eq!(call(&path, "switch_cat", json!({"id":id}))["isError"], true);
        }
        assert_eq!(cats::load(&path).unwrap().len(), 1);
        assert_eq!(
            call(&path, "delete_cat", json!({"id":"my-cat"}))["isError"],
            false
        );
        let settings = config::try_load(&path).unwrap();
        assert!(settings.reminder_enabled);
        assert_eq!(settings.x, Some(-500));
        assert_eq!(settings.coat, "tuxedo");
    }

    #[test]
    fn stdout_contains_only_json_responses() {
        let dir = tempfile::tempdir().unwrap();
        let input =
            b"{\n{\"method\":\"notifications/initialized\"}\n{\"id\":2,\"method\":\"ping\"}\n";
        let mut out = Vec::new();
        serve(&dir.path().join("settings.json"), &input[..], &mut out).unwrap();
        let responses: Vec<Value> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(responses.len(), 2);
        assert_eq!(responses[0]["error"]["code"], -32700);
        assert_eq!(responses[1]["result"], json!({}));
    }
}
