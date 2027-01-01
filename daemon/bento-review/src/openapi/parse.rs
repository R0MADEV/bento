//! A spec flattened into the endpoints it declares.

use serde_json::{Map, Value};

use super::example::example_of;
use super::{ApiEndpoint, ApiSpec};

const METHODS: [&str; 7] = ["get", "post", "put", "patch", "delete", "head", "options"];
/// What a spec with neither title nor host is called.
const UNTITLED: &str = "API";

/// The endpoints `spec` declares, each at its path from the environment's base.
pub fn parse(spec: &Value, spec_url: &str) -> ApiSpec {
    let mut endpoints = Vec::new();
    let Some(paths) = spec.get("paths").and_then(Value::as_object) else {
        return ApiSpec { title: title_of(spec), spec_url: spec_url.to_string(), endpoints };
    };
    let prefix = prefix_of(spec);
    let refs = refs_of(spec);
    for (path, item) in paths {
        for method in METHODS {
            let Some(operation) = item.get(method) else { continue };
            endpoints.push(ApiEndpoint {
                method: method.to_uppercase(),
                path: format!("{prefix}{path}"),
                summary: summary_of(operation),
                body: body_of(operation, &refs),
                headers: headers_of(operation),
            });
        }
    }
    ApiSpec { title: title_of(spec), spec_url: spec_url.to_string(), endpoints }
}

/// Its `info.title`, else its host, else "API".
fn title_of(spec: &Value) -> String {
    let title = spec.pointer("/info/title").and_then(Value::as_str).filter(|title| !title.is_empty());
    let host = spec.get("host").and_then(Value::as_str);
    title.or(host).unwrap_or(UNTITLED).to_string()
}

/// The path its operations hang from: OpenAPI 3's first server's, Swagger
/// 2's `basePath`. Never a host, which is the environment's.
fn prefix_of(spec: &Value) -> String {
    let server = spec.pointer("/servers/0/url").and_then(Value::as_str);
    let base_path = spec.get("basePath").and_then(Value::as_str);
    let Some(raw) = server.or(base_path) else { return String::new() };
    path_part(raw).trim_end_matches('/').to_string()
}

/// `url` without its scheme and host: `https://api.x.com/v1` → `/v1`.
pub fn path_part(url: &str) -> &str {
    let Some((_, rest)) = url.split_once("://") else { return url };
    match rest.find('/') {
        Some(slash) => &rest[slash..],
        None => "",
    }
}

fn refs_of(spec: &Value) -> Map<String, Value> {
    let schemas = spec.pointer("/components/schemas").or_else(|| spec.get("definitions"));
    schemas.and_then(Value::as_object).cloned().unwrap_or_default()
}

fn summary_of(operation: &Value) -> String {
    let summary = operation.get("summary").and_then(Value::as_str).filter(|summary| !summary.is_empty());
    let id = operation.get("operationId").and_then(Value::as_str);
    summary.or(id).unwrap_or("").to_string()
}

/// A JSON body: the example the spec gives, else one made from its schema.
/// JSON is preferred, else the first media type; Swagger 2 keeps it in a
/// `body` parameter.
fn body_of(operation: &Value, refs: &Map<String, Value>) -> String {
    let content = operation.pointer("/requestBody/content").and_then(Value::as_object);
    let media = content.and_then(|content| content.get("application/json").or_else(|| content.values().next()));
    let example = example_in(media, operation, refs);
    let Some(example) = example else { return String::new() };
    serde_json::to_string_pretty(&example).unwrap_or_default()
}

fn example_in(media: Option<&Value>, operation: &Value, refs: &Map<String, Value>) -> Option<Value> {
    if let Some(given) = media.and_then(|media| media.get("example")) {
        return Some(given.clone());
    }
    if let Some(schema) = media.and_then(|media| media.get("schema")) {
        return example_of(Some(schema), refs, 0);
    }
    let schema = body_parameter(operation)?;
    example_of(Some(schema), refs, 0)
}

fn body_parameter(operation: &Value) -> Option<&Value> {
    let parameters = operation.get("parameters").and_then(Value::as_array)?;
    for parameter in parameters {
        if parameter.get("in").and_then(Value::as_str) == Some("body") {
            return parameter.get("schema");
        }
    }
    None
}

/// Its header parameters as `Name: value` lines.
fn headers_of(operation: &Value) -> String {
    let Some(parameters) = operation.get("parameters").and_then(Value::as_array) else { return String::new() };
    let mut lines = Vec::new();
    for parameter in parameters {
        if parameter.get("in").and_then(Value::as_str) != Some("header") {
            continue;
        }
        let Some(name) = parameter.get("name").and_then(Value::as_str) else { continue };
        let value = match parameter.get("example") {
            Some(Value::String(text)) => text.clone(),
            Some(other) => other.to_string(),
            None => String::new(),
        };
        lines.push(format!("{name}: {value}"));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn only(spec: Value) -> ApiEndpoint {
        let parsed = parse(&spec, "http://localhost:8000/api/docs.json");
        assert_eq!(parsed.endpoints.len(), 1, "{:?}", parsed.endpoints);
        parsed.endpoints.into_iter().next().unwrap()
    }

    #[test]
    fn each_operation_is_an_endpoint_with_its_method_path_and_summary() {
        let spec = json!({ "openapi": "3.0.0", "info": { "title": "APS" }, "paths": {
            "/users": { "get": { "summary": "List users" }, "post": { "operationId": "createUser" } },
            "/users/{id}": { "delete": {} },
        } });
        let parsed = parse(&spec, "http://localhost:8000/openapi.json");
        assert_eq!(parsed.title, "APS");
        assert_eq!(parsed.spec_url, "http://localhost:8000/openapi.json");
        let read: Vec<(&str, &str, &str)> = parsed.endpoints.iter().map(|e| (e.method.as_str(), e.path.as_str(), e.summary.as_str())).collect();
        assert_eq!(read, [("GET", "/users", "List users"), ("POST", "/users", "createUser"), ("DELETE", "/users/{id}", "")]);
    }

    #[test]
    fn the_server_s_path_prefixes_every_endpoint_but_not_its_host() {
        let relative = json!({ "openapi": "3.0.0", "servers": [{ "url": "/api/v3/" }], "paths": { "/pets": { "get": {} } } });
        assert_eq!(only(relative).path, "/api/v3/pets");
        // The host is the environment's: main's, or a worktree's.
        let absolute = json!({ "openapi": "3.0.0", "servers": [{ "url": "https://api.example.com/v1" }], "paths": { "/pets": { "get": {} } } });
        assert_eq!(only(absolute).path, "/v1/pets");
        let root = json!({ "openapi": "3.0.0", "servers": [{ "url": "http://localhost:8000" }], "paths": { "/pets": { "get": {} } } });
        assert_eq!(only(root).path, "/pets");
    }

    #[test]
    fn swagger_2_s_base_path_prefixes_every_endpoint() {
        let spec = json!({ "swagger": "2.0", "host": "api.example.com", "basePath": "/v2/", "paths": { "/pets": { "get": {} } } });
        assert_eq!(only(spec).path, "/v2/pets");
    }

    #[test]
    fn the_body_is_the_example_given_else_one_made_from_the_schema() {
        let given = json!({ "openapi": "3.0.0", "paths": { "/a": { "post": { "requestBody": { "content": { "application/json": { "example": { "name": "x" } } } } } } } });
        assert_eq!(only(given).body, "{\n  \"name\": \"x\"\n}");
        let schema = json!({ "openapi": "3.0.0", "paths": { "/a": { "post": { "requestBody": { "content": { "application/json": { "schema": {
            "type": "object", "properties": { "age": { "type": "integer" }, "tags": { "type": "array", "items": { "type": "string" } }, "ok": { "type": "boolean" } }
        } } } } } } } });
        let body: Value = serde_json::from_str(&only(schema).body).unwrap();
        assert_eq!(body, json!({ "age": 0, "tags": [""], "ok": false }));
    }

    #[test]
    fn a_schema_s_ref_is_resolved_in_components_or_definitions() {
        let v3 = json!({ "openapi": "3.0.0", "components": { "schemas": { "Pet": { "type": "object", "properties": { "name": { "type": "string", "example": "Rex" } } } } },
            "paths": { "/pets": { "post": { "requestBody": { "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Pet" } } } } } } } });
        assert_eq!(serde_json::from_str::<Value>(&only(v3).body).unwrap(), json!({ "name": "Rex" }));
        let v2 = json!({ "swagger": "2.0", "definitions": { "Pet": { "type": "object", "properties": { "id": { "type": "integer" } } } },
            "paths": { "/pets": { "post": { "parameters": [{ "in": "body", "name": "pet", "schema": { "$ref": "#/definitions/Pet" } }] } } } });
        assert_eq!(serde_json::from_str::<Value>(&only(v2).body).unwrap(), json!({ "id": 0 }));
    }

    #[test]
    fn without_json_the_first_content_type_is_used_and_binary_is_left_out() {
        let form = json!({ "openapi": "3.0.0", "paths": { "/a": { "post": { "requestBody": { "content": { "application/xml": { "example": "<a/>" } } } } } } });
        assert_eq!(only(form).body, "\"<a/>\"");
        let upload = json!({ "openapi": "3.0.0", "paths": { "/a": { "post": { "requestBody": { "content": { "application/octet-stream": { "schema": { "type": "string", "format": "binary" } } } } } } } });
        assert_eq!(only(upload).body, "");
    }

    #[test]
    fn header_parameters_become_its_headers() {
        let spec = json!({ "openapi": "3.0.0", "paths": { "/a": { "get": { "parameters": [
            { "in": "header", "name": "X-Tenant", "example": "acme" }, { "in": "header", "name": "X-Trace" }, { "in": "query", "name": "q" }
        ] } } } });
        assert_eq!(only(spec).headers, "X-Tenant: acme\nX-Trace: ");
    }

    #[test]
    fn a_spec_without_paths_has_no_endpoints_and_is_named_by_its_host_else_api() {
        let parsed = parse(&json!({ "swagger": "2.0", "host": "api.example.com" }), "");
        assert!(parsed.endpoints.is_empty());
        assert_eq!(parsed.title, "api.example.com");
        assert_eq!(parse(&json!({}), "").title, "API");
    }
}
