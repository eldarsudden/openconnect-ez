#!/usr/bin/env python3
"""Exercise the packaged libopenconnect frontend against a local TLS fixture."""
import errno
import http.server
import json
import os
from pathlib import Path
import pty
import secrets
import select
import signal
import ssl
import subprocess
import sys
import tempfile
import termios
import threading
import time
from urllib.parse import parse_qs, urlsplit
import xml.etree.ElementTree as ET

TOKEN = secrets.token_hex(16)
PREFIX = f"\x1eOC_EZ_{TOKEN}:auth:".encode()
PASSWORD = "fixture-vpn-Привет"
OTP = "123456"
USERNAME = "fixture-user-Привет"


def authentication_form(name, label, *, status=None, message=None, group=False):
    doc = ET.Element("config-auth", client="vpn", type="auth-request")
    ET.SubElement(doc, "version", who="sg").text = "9.0"
    auth = ET.SubElement(doc, "auth", id="main")
    if status:
        ET.SubElement(auth, "error").text = status
    if message:
        ET.SubElement(auth, "message").text = message
    form = ET.SubElement(auth, "form", method="post", action="/")
    if group:
        choice = ET.SubElement(form, "select", name="group_list", label="VPN group")
        ET.SubElement(choice, "option", value="employees").text = "Employees"
        ET.SubElement(choice, "option", value="contractors").text = "Contractors"
    if name == "password":
        ET.SubElement(form, "input", type="text", name="username", label="Username:")
    ET.SubElement(form, "input", type="password", name=name, label=label)
    return ET.tostring(doc, encoding="utf-8", xml_declaration=True)


class Gateway(http.server.BaseHTTPRequestHandler):
    replies = []
    gp_replies = []
    group_fixture = False
    selected_groups = []
    manual_replies = []

    def log_message(self, *_):
        pass

    def do_POST(self):
        body = self.rfile.read(int(self.headers["Content-Length"]))
        path = urlsplit(self.path).path
        if path == "/ssl-vpn/prelogin.esp":
            self.send_xml(b"<prelogin-response><authentication-message>Fixture sign-in</authentication-message></prelogin-response>")
            return
        if path == "/ssl-vpn/login.esp":
            self.gp_replies.append(parse_qs(body.decode()))
            self.send_error(500)
            return
        request = ET.fromstring(body)
        fields = {child.tag: child.text for child in request.findall("./auth/*")}
        if self.group_fixture:
            selected = request.findtext("./group-select")
            if selected:
                self.selected_groups.append(selected)
            if fields:
                self.manual_replies.append(fields)
                self.send_error(403)
            else:
                self.send_xml(authentication_form("password", "Password:", group=True))
            return
        if fields:
            self.replies.append(fields)
        if not fields:
            response = authentication_form("password", "Password:")
        elif len(self.replies) == 1:
            response = authentication_form("password", "Password:", status="Login error.")
        elif len(self.replies) == 2:
            response = authentication_form("otp", "Response:", message="Введите OTP-код")
        else:
            # Stop after sign-in. There is deliberately no CONNECT or TUN fixture.
            self.send_error(403)
            return
        self.send_xml(response)

    def send_xml(self, response):
        self.send_response(200)
        self.send_header("Content-Type", "text/xml")
        self.send_header("Content-Length", str(len(response)))
        self.end_headers()
        self.wfile.write(response)


def until(fd, buffer, predicate):
    deadline = time.monotonic() + 10
    while not predicate(buffer):
        remaining = max(0, deadline - time.monotonic())
        if not select.select([fd], [], [], remaining)[0]:
            raise AssertionError(f"Timed out waiting for the worker: {buffer!r}")
        try:
            chunk = os.read(fd, 4096)
        except OSError as error:
            if error.errno != errno.EIO:
                raise
            chunk = b""
        if not chunk:
            raise AssertionError(f"Worker exited before expected output: {buffer!r}")
        buffer.extend(chunk)


def auth_frames(buffer):
    return [
        json.loads(part.split(b"\x1f", 1)[0])
        for part in buffer.split(PREFIX)[1:]
        if b"\x1f" in part
    ]


def secret(label, context=None):
    return {"Secret": {"label": label, "context": context, "kind": "Vpn"}}


def run_worker(executable, cert, port, protocol, path, prompts, *, saved_username=True):
    pid, terminal = pty.fork()
    if pid == 0:
        args = [
            str(executable), f"--protocol={protocol}",
            "--no-dtls", f"--cafile={cert}", "--script=/usr/bin/false",
            f"--session-token={TOKEN}",
            "--", f"https://127.0.0.1:{port}{path}",
        ]
        if saved_username:
            args.insert(1, "--user=fixture-user")
        os.execv(executable, args)
    buffer = bytearray()
    reaped = False
    try:
        for sequence, (expected, answer) in enumerate(prompts, 1):
            def has_prompt(data):
                return any(
                    f["sequence"] == sequence and f["request"]
                    for f in auth_frames(data)
                )

            until(terminal, buffer, has_prompt)
            frame = next(f for f in auth_frames(buffer)
                         if f["sequence"] == sequence and f["request"])
            request = frame["request"]
            if "Certificate" in expected:
                details = request["Certificate"]
                assert details["reason"] and details["fingerprint"].startswith("pin-sha256:")
                request = {"Certificate": {"host": details["host"], "port": details["port"]}}
            assert request == expected, request
            assert not termios.tcgetattr(terminal)[3] & termios.ECHO
            os.write(terminal, b"\x03" if answer is None else (answer + "\n").encode())
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            if select.select([terminal], [], [], 0.05)[0]:
                try:
                    buffer.extend(os.read(terminal, 4096))
                except OSError as error:
                    if error.errno != errno.EIO:
                        raise
            exited, status = os.waitpid(pid, os.WNOHANG)
            if exited:
                reaped = True
                break
        assert reaped, "Worker failed to exit"
        assert os.waitstatus_to_exitcode(status) == (0 if prompts[-1][1] is None else 1), repr(buffer)
    finally:
        if not reaped:
            os.kill(pid, signal.SIGTERM)
        os.close(terminal)
        if not reaped:
            os.waitpid(pid, 0)
    for value in (PASSWORD, OTP, USERNAME):
        assert value.encode() not in buffer.replace(TOKEN.encode(), b""), value
    assert [(f["sequence"], f["request"] is not None) for f in auth_frames(buffer)] == [
        (sequence, start) for sequence in range(1, len(prompts) + 1) for start in (True, False)
    ]


def main():
    executable = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory(prefix="oc-ez-library-worker-") as directory:
        cert = Path(directory) / "cert.pem"
        key = Path(directory) / "key.pem"
        config = Path(directory) / "openssl.conf"
        config.write_text(
            "[req]\ndistinguished_name=dn\nx509_extensions=ext\nprompt=no\n"
            "[dn]\nCN=127.0.0.1\n[ext]\nsubjectAltName=IP:127.0.0.1\n"
        )
        other_cert = Path(directory) / "other-cert.pem"
        for certificate, private_key in [(cert, key), (other_cert, Path(directory) / "other-key.pem")]:
            subprocess.run(
                ["openssl", "req", "-x509", "-nodes", "-newkey", "rsa:2048", "-days", "1",
                 "-config", config, "-keyout", private_key, "-out", certificate],
                check=True, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
            )
        with http.server.HTTPServer(("127.0.0.1", 0), Gateway) as server:
            context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            context.load_cert_chain(cert, key)
            server.socket = context.wrap_socket(server.socket, server_side=True)
            thread = threading.Thread(target=server.serve_forever)
            thread.start()
            try:
                run_worker(executable, cert, server.server_port, "anyconnect", "/", [
                    (secret("Password:"), None),
                ])
                assert not Gateway.replies
                run_worker(executable, cert, server.server_port, "anyconnect", "/", [
                    (secret("Password:"), PASSWORD),
                    (secret("Password:", "Login error."), PASSWORD),
                    (secret("Response:", "Введите OTP-код"), OTP),
                ])
                assert Gateway.replies == [
                    {"username": "fixture-user", "password": PASSWORD},
                    {"username": "fixture-user", "password": PASSWORD},
                    {"otp": OTP},
                ], Gateway.replies
                run_worker(executable, cert, server.server_port, "gp", "/gateway", [
                    (secret("Password:", "Fixture sign-in"), PASSWORD),
                ])
                assert len(Gateway.gp_replies) == 1, Gateway.gp_replies
                assert Gateway.gp_replies[0]["user"] == ["fixture-user"]
                assert Gateway.gp_replies[0]["passwd"] == [PASSWORD]
                certificate = {"Certificate": {"host": "127.0.0.1", "port": server.server_port}}
                run_worker(executable, other_cert, server.server_port, "anyconnect", "/", [
                    (certificate, "no"),
                ])
                run_worker(executable, other_cert, server.server_port, "anyconnect", "/", [
                    (certificate, "yes"),
                    (secret("Password:"), None),
                ])
                assert len(Gateway.replies) == 3
                Gateway.group_fixture = True
                run_worker(executable, cert, server.server_port, "anyconnect", "/", [
                    ({"Choice": {"label": "VPN group", "context": None,
                                 "choices": ["Employees", "Contractors"]}}, "1"),
                    ({"Text": {"label": "Username:", "context": None}}, USERNAME),
                    (secret("Password:"), PASSWORD),
                ], saved_username=False)
                assert Gateway.selected_groups and set(Gateway.selected_groups) == {"contractors"}
                assert Gateway.manual_replies == [{"username": USERNAME, "password": PASSWORD}]
            finally:
                server.shutdown()
                thread.join()
    print("Library worker verified: AnyConnect and GlobalProtect sign-in, OTP, group selection, certificate decisions and cancellation")


if __name__ == "__main__":
    main()
