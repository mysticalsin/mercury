# every-address

## 1. Any signed-in person, even one from another workspace, can push the server to gigabytes of memory with one request.

Verdict: confirmed, severity high

Who: Attacker 2 or 3: any account on the server. Membership of the workspace named in the address is not needed.

Proof: As Cem (not a member of Studio), 3.0 MB JSON bodies of the form {"a":[0,0,...]}: POST /api/w/<Studio>/action/todo.create -> 413 'too large'; POST /api/w/<Studio>/action/upload -> 404 'This workspace isn't available' (read and parsed, then refused); POST /api/w/<Studio>/sent/upload -> 422 (read and parsed). Then one 24.0 MB body to /api/w/<Studio>/action/upload -> 404 after 0.56 s. vmmap on my own server: physical footprint 333.5 MB before, 2.0 GB (current and peak) after. I did not try to crash it and did not send the full 102 MB.

Where: crates/local-brain-server/src/crew/guard.rs:122 (the 102,000,000-byte limit, line 17, applies to any path ending in /upload, so an {op} or {id} segment named 'upload' gets it); crates/local-brain-server/src/crew/mod.rs:351 and 368 (default body limit off) and 417-425 (Body parses the whole body into a Map<String, Value> before any membership check); crew/people.rs:377 (act takes an untyped map).

Harm: About 70 bytes of memory per byte sent in this test. deploy/render.yaml runs on 512 MB, so if the ratio holds a body of a few MB gets the process killed and the whole server is down for everybody, as often as the request is repeated. At the permitted 102 MB it would be several GB on any host. Linux figures may differ from this macOS measurement.

Repair (first agent): In fits(), give the large limit only to the literal upload routes (match on the matched route, not on how the path ends). On those routes check membership of {wid} before reading the body, and deserialize straight into the typed struct with no intermediate Map. Also consider bounding the number of JSON elements. Tests: a 3 MB POST to /api/w/{wid}/action/upload answers 413; a large POST to /api/w/{other}/sent/upload by a non-member is refused without the body being parsed.

Second agent: Own box on port 47575, as Cem (not a member of Studio). A 3.0 MB body {"a":[0,0,...]} gave these answers. POST /api/w/<Studio>/action/todo.create: 413, no memory growth. POST .../upload (multipart route): 404, no growth, so membership is checked first there. POST .../action/upload: 404, peak 232 MB from a 12 MB base. POST .../sent/upload: 422, about 115 MB more (parsed once). A made-up workspace id, /api/invitations/upload and /api/w/<Studio>/outside/upload also accept the large size. An 8 MB body to action/upload peaked at 597 MB from one request, above the 512 MB in deploy/render.yaml. The ratio is about 73 bytes per byte at 2, 3 and 8 MB, so gigabytes follow at about 28 MB, and the allowed 102 MB would be about 7 GB (calculated; I did not send more than 8 MB as one of these arrays).

Refused before the body is read: no cookie (401), no X-Mercury (403), foreign Origin (403). No proxy limit stops it: deploy/Caddyfile has none. My server log had no line for any of these requests.

Cause read in code: crew/guard.rs:122 (suffix match), crew/mod.rs:351 (default limit off), crew/mod.rs:419-424 (parse into Map, then a second copy through from_value) before crew/people.rs:373 act reaches state.edit. serde_json has preserve_order on (Cargo.toml:56), which makes each Value large.

What the report misses: the ordinary 2 MB limit is enough too. 1.99 MB to action/todo.create peaked at 158 MB once, 384 MB with 4 at once and 635 MB with 8 at once. These peaks are macOS with the allocator's large cache off. With the default cache, footprint also stayed high between requests (1.75 GB after 12 in a row), which I read as allocator behaviour, not a leak. Linux was not measured, and I did not try to crash the server.

Tooling note: the sandbox hides processes from earlier commands, so I stopped my own first test server with one command run outside the sandbox, after checking its command line. All my servers are stopped.

Repair (second agent): The proposed suffix fix alone is not enough, because 8 requests of 2 MB still pass 512 MB. Smallest repair that closes the cause: in Body::from_request, before serde, count the commas, '[' and '{' outside strings and refuse above a fixed number such as 100,000. This covers every route that uses Body, at both size limits. 100,000 should be far above any real form (assumed, not checked op by op). Also give the 102 MB limit only when the matched route is /api/w/{wid}/upload, /api/w/{wid}/sent/upload or /api/moves/upload. On sent/upload, check membership before reading the body, since one long string of 100 MB would still be held more than once. Deserializing straight into a typed struct does not help act, whose payload is an untyped map; if it is done, keep the check that the body is an object. Tests: 1.9 MB of [0,0,...] to action/todo.create is refused without being built; 3 MB to action/upload answers 413; a large sent/upload by a non-member is refused before the body is read. crates/local-brain-server/src/crew/mod.rs:419-424 (the root cause: any number of JSON elements is built, twice, before any membership check); crew/guard.rs:17 and :122 (102 MB for any path ending in /upload); crew/mod.rs:351 and :368; crew/people.rs:373; crew/sent.rs:38.

## 2. Every member's /api/overview gives the absolute folder of their notes on the server.

Verdict: not judged yet, severity note

Who: Attacker 3: any signed-in person, or a script running with their session.

Proof: GET /api/overview as Ben -> 200 {"workspace_path":".../every-address/data/people/<account instance>/notes","device_name":"MacBook Pro",...}. On this Mac device_name is the computer's name; by reading, on Linux it is HOSTNAME.

Where: crates/workspace-core/src/vault.rs:833 (and the device_name line after it), served by api_overview in crates/local-brain-server/src/lib.rs:331-333 through folder_routes::light.

Harm: Small: it shows the server's data layout and host name. It goes against the rule the code states for AI keys ('its folders are nobody's to know', connect_routes.rs:208). It gives no access by itself.

Repair (first agent): When guard::policy::on_server(), blank workspace_path and device_name in the overview. Test: no server answer to a member contains the data folder's path.

Second agent: 

Repair (second agent):  

## Also: A read-only AI-tool key can make the server use about 230 MB with one 6 MB call to /mcp.

Severity medium, shown: True

Who: Attacker 7: an agent or tool holding any valid key, including a read-only one. An unknown key is refused before the body is read.

Proof: Cem made a key with default (read only) access: POST /api/connect/clients {"name":"t"} answered 201. POST /mcp with that Bearer key and a 5.9 MB JSON array wrapped in an object answered 400 'This is not a JSON-RPC 2.0 request.' Peak footprint went from 12 MB to 231 MB. The same body with an unknown key answered 401 with no growth. By calculation, three at once pass 512 MB; I did not send them concurrently.

Where: crates/mcp-server/src/lib.rs:306 parses the whole body into a Value before clients::check (line 310) and before the per-minute limit (line 316); crates/local-brain-server/src/connect_routes.rs:23 (MCP_LIMIT, 6 MB).

Harm: An agent that was talked into it, or a leaked read-only key, can get the server process killed for everybody with a few parallel calls. The request-per-minute limit does not help, because it is counted after the parse.

Repair: Use the same element-count check as for Body before serde_json::from_slice in handle_http_with. Test: a 5 MB array sent with a valid key is refused without being built.

## Also: Any member can make the server hold a body of up to 210 MB in memory on the notes-archive import.

Severity medium, shown: True

Who: Attacker 2 or 3: any account on the server.

Proof: As Cem: POST /api/import/noura with 150 MB of zero bytes answered 422 'This zip file could not be read' after 0.22 s, and peak footprint went from 11 MB to 168 MB, so the whole body is read into memory. By calculation, three such requests at once, or two near 210 MB plus unpacking, come to 420 to 510 MB or more on the 512 MB host. I did not send them concurrently and did not test a valid archive.

Where: crates/local-brain-server/src/vault_routes.rs:23 (ARCHIVE_BODY, 210 MB) and :498-499 (body taken as Bytes); door/rules.rs:313 (every signed-in person may send it).

Harm: A few parallel requests can exhaust the memory of the default host and stop the server for everybody.

Repair: On a server, lower the limit for this route or stream the body to a file, and allow one import at a time. Test: a second large import while one is running is refused before its body is read.
