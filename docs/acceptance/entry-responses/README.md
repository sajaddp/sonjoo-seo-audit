# Actual entry-response CLI parity

`python3 scripts/verify_entry_responses.py --reference ../reference --output parity-artifacts/entry-responses` builds the native CLI, verifies the pinned reference commit, and runs both actual CLIs against the same HTTP server.

All 24 scenarios matched in the recorded run. Transient 429/503 responses recover on the third page request; exhausted responses stop after four page requests. Both missing and zero Retry-After headers are covered with `max_retry_after_ms = 0`. Entry preflight requests are counted separately. The corpus also checks empty/whitespace/204 responses, content sniffing without Content-Type, uppercase HTML, ASCII versus non-ASCII tag boundaries, JSON 200/404, HTML 403/404, and a redirect to an HTML 404.

The comparison keeps exit codes, error codes/messages/hints, request counts, actual Accept header values and complete valid reports exact. Only top-level report/error timestamps are omitted. The committed summary and differences record the latest verified run. Re-running the script retains raw reports, stdout/stderr and request traces in the selected output directory. The summary records the tested native binary's SHA-256.

This check detects duplicated Accept headers and CLI error prefix/code/hint drift.
