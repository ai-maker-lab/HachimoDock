"""Exercise the board and desktop implementations over two pipes and real TLS."""
from pathlib import Path
import os
import shutil
import socket
import ssl
import subprocess
import threading

import pytest

ROOT = Path(__file__).resolve().parents[2]
STUB = ROOT / "firmware/tests/component_usb_host"

def test_component_usb_tls_and_ordered_delivery(tmp_path):
    rustc = os.getenv("PETUI_TEST_RUSTC") or shutil.which("rustc")
    serde = os.getenv("PETUI_TEST_SERDE_JSON")
    if not rustc or not serde:
        pytest.skip("supply native rustc and the existing desktop serde_json rlib")
    board, desktop = tmp_path/"board", tmp_path/"desktop"
    cj = ROOT/"firmware/tests/vendor/cjson"
    subprocess.run(["cc","-std=c11","-D_DEFAULT_SOURCE","-Wall","-Wextra","-Werror",
        "-I"+str(STUB),"-I"+str(ROOT/"firmware/main"),"-I"+str(cj),
        str(STUB/"board.c"),str(ROOT/"firmware/main/pet_component_usb_tunnel.c"),
        str(cj/"cJSON.c"),"-pthread","-o",str(board)],check=True)
    subprocess.run([rustc,"--edition=2021","-L","dependency="+str(Path(serde).parent),
        "--extern","serde_json="+serde,str(STUB/"desktop.rs"),"-o",str(desktop)],check=True)
    key, cert = tmp_path/"key.pem", tmp_path/"cert.pem"
    subprocess.run(["openssl","req","-newkey","rsa:2048","-nodes","-x509","-days","1",
        "-subj","/CN=fixture.example","-addext","subjectAltName=DNS:fixture.example",
        "-keyout",str(key),"-out",str(cert)],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,check=True)
    server=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER);server.load_cert_chain(cert,key)
    client=ssl.create_default_context(cafile=str(cert))
    body=bytes(range(256))*65
    received=[]
    with socket.create_server(("127.0.0.1",0)) as listener:
        listener.settimeout(10)
        def serve():
            conn,_=listener.accept()
            with server.wrap_socket(conn,server_side=True) as tls:
                tls.settimeout(6);data=bytearray()
                while len(data)<len(body):
                    chunk=tls.recv(2048)
                    if not chunk:break
                    data.extend(chunk)
                received.append(bytes(data))
                tls.sendall(body[::-1])
        worker=threading.Thread(target=serve,daemon=True);worker.start()
        rx,tx=os.pipe()
        b=subprocess.Popen([board],stdin=rx,stdout=subprocess.PIPE,bufsize=0)
        os.close(rx)
        d=None
        try:
            port=int(b.stdout.readline())
            d=subprocess.Popen([desktop,"127.0.0.1:"+str(listener.getsockname()[1])],stdin=b.stdout,stdout=tx)
            os.close(tx);tx=None
            with socket.create_connection(("127.0.0.1",port),timeout=10) as raw:
                with client.wrap_socket(raw,server_hostname="fixture.example") as tls:
                    tls.sendall(body)
                    actual=bytearray()
                    while len(actual)<len(body):
                        piece=tls.recv(4096)
                        if not piece:break
                        actual.extend(piece)
                    assert actual==body[::-1]
            worker.join(10)
            assert received==[body]
        finally:
            if tx is not None:os.close(tx)
            for proc in (b,d):
                if proc:
                    proc.terminate();proc.wait(timeout=5)
