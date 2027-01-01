from handy_live.cleanup import diff_ops, norm, summary


def ops_of(raw, cleaned):
    return [(o["op"], o.get("from"), o.get("to")) for o in diff_ops(raw, cleaned)]


def test_norm_ignores_case_and_punctuation():
    assert norm("Claude,") == "claude"
    assert norm("I'm") == "i'm"


def test_fillers_are_deleted_and_forms_are_changed():
    assert ops_of("so um i want to test", "So I want to test.") == [
        ("change", "so", "So"),
        ("del", "um", None),
        ("change", "i", "I"),
        ("keep", "want", "want"),
        ("keep", "to", "to"),
        ("change", "test", "test."),
    ]


def test_repeats_are_deleted():
    ops = ops_of("i'm not i'm not worried", "I'm not worried.")
    assert [o[0] for o in ops].count("del") == 2
    assert ops[-1] == ("change", "worried", "worried.")


def test_rewrites_are_delete_then_insert():
    assert ops_of("i wanna go", "I want to go.") == [
        ("change", "i", "I"),
        ("del", "wanna", None),
        ("ins", None, "want"),
        ("ins", None, "to"),
        ("change", "go", "go."),
    ]


def test_every_cleaned_word_appears_in_order():
    raw, cleaned = "uh so the the build is uh broken", "So the build is broken."
    assert (
        " ".join(o["to"] for o in diff_ops(raw, cleaned) if o["op"] != "del") == cleaned
    )
    assert (
        " ".join(o["from"] for o in diff_ops(raw, cleaned) if o["op"] != "ins") == raw
    )


def test_empty_and_summary():
    assert diff_ops("", "") == []
    assert summary(diff_ops("so um hi", "So hi.")) == "Removed 1 word, fixed 2."
    assert summary(diff_ops("i wanna go", "I want to go.")) == "Removed 1 word, fixed 2, added 2."
    assert summary(diff_ops("hi there", "Hi there.")) == "Fixed 2 words."
    assert summary(diff_ops("hi", "hi")) == "Already clean."


def test_messages_use_the_control_line_only_for_s1_models():
    from handy_live.cleanup import messages

    s1 = messages("so um hi", "s1-mini")
    assert len(s1) == 1 and s1[0]["content"].startswith("[Styling:")
    other = messages("so um hi", "qwen3:4b")
    assert other[0]["role"] == "system" and other[1]["content"] == "so um hi"


def test_cleanup_returns_raw_text_when_the_model_is_unreachable():
    from handy_live.cleanup import cleanup

    assert cleanup("so um hi", timeout=0.5, url="http://127.0.0.1:9/x") == "so um hi"


def test_a_local_address_never_uses_a_proxy(monkeypatch):
    import http.server
    import threading

    from handy_live.cleanup import cleanup, is_local

    class Model(http.server.BaseHTTPRequestHandler):
        def do_POST(self):
            self.rfile.read(int(self.headers["Content-Length"]))
            body = b'{"choices": [{"message": {"content": "So hi."}}]}'
            self.send_response(200)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *args):
            pass

    with http.server.HTTPServer(("127.0.0.1", 0), Model) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        # Nothing listens on the proxy address, so a request through it fails.
        monkeypatch.setenv("http_proxy", "http://127.0.0.1:9")
        monkeypatch.delenv("no_proxy", raising=False)
        monkeypatch.delenv("NO_PROXY", raising=False)
        url = f"http://127.0.0.1:{server.server_port}/v1/chat/completions"
        assert cleanup("so um hi", url=url) == "So hi."
        server.shutdown()
    assert is_local("http://localhost:1/x") and is_local("http://[::1]:1/x")
    assert not is_local("https://example.com/v1") and not is_local("http://127.example.com/")
