# Toko SynapticAI tiruan untuk uji layar
import sys
import json,time
from http.server import *
from urllib.parse import urlparse
KEYS=[dict(id="k1",label="Kerja",keyPrefix="sk-syn-aaaa",revealable=True,isActive=True,creditUsd=4.5,state="active",allowedModels=[]),
dict(id="k2",label="Belajar",keyPrefix="sk-syn-bbbb",revealable=True,isActive=True,tokenCap=1000000,usedToken=250000,state="active",allowedModels=[]),
dict(id="k3",label="Lama",keyPrefix="sk-syn-cccc",revealable=True,isActive=True,state="expired",allowedModels=[])]
DUA=[dict(id="k4",label="Kunci dua",keyPrefix="sk-syn-dddd",revealable=True,isActive=True,creditUsd=2,state="active",allowedModels=[])]
M={"sk-syn-k4":["syn-pro","syn-cepat"],"sk-syn-k1":["syn-pro","syn-cepat"],"sk-syn-k2":["syn-belajar"]}
n={}
class H(BaseHTTPRequestHandler):
    def log_message(s,*a): print(s.command,s.path,flush=True)
    def j(s,c,v,h={}):
        b=json.dumps(v).encode(); s.send_response(c); s.send_header("content-type","application/json"); s.send_header("content-length",str(len(b)))
        for k,x in h.items(): s.send_header(k,x)
        s.end_headers(); s.wfile.write(b)
    def body(s): return json.loads(s.rfile.read(int(s.headers.get("content-length",0))) or b"{}")
    def key(s): return (s.headers.get("authorization") or "")[7:]
    def do_GET(s):
        p=urlparse(s.path).path
        if p=="/v1/models":
            if s.key() not in M: return s.j(401,{"error":{"message":"invalid key"}})
            c=n[s.key()]=n.get(s.key(),0)+1
            l=M[s.key()]+([f"syn-baru-{c}"] if c>1 else [])
            return s.j(200,{"data":[{"id":x} for x in l]})
        c=s.headers.get("cookie") or ""
        if "ra_session=tok" not in c: return s.j(401,{"code":"unauthorized","message":"Silakan masuk."})
        host="http://"+s.headers["host"]
        s.j(200,{"items":[dict(k,baseUrl=host+"/v1") for k in (DUA if "tok2" in c else KEYS)]})
    def do_POST(s):
        b=s.body(); p=s.path
        if p=="/v1/chat/completions":
            s.send_response(200); s.send_header("content-type","text/event-stream"); s.end_headers()
            last=b["messages"][-1]
            def ev(d,f=None): s.wfile.write(("data: "+json.dumps({"choices":[{"index":0,"delta":d,"finish_reason":f}]})+"\n\n").encode()); s.wfile.flush()
            if last["role"]!="tool":
                ev({"tool_calls":[{"index":0,"id":"c1","type":"function","function":{"name":"write","arguments":json.dumps({"path":"halo.txt","content":"halo dari toko tiruan\n"})}}]}); ev({},"tool_calls")
            else:
                for w in "Berkas **halo.txt** sudah dibuat. Isinya:\n\n```\nhalo dari toko tiruan\n```\n\n- Satu berkas baru\n- Tidak ada yang lain diubah".split(" "): ev({"content":w+" "}); time.sleep(.03)
                ev({},"stop")
            s.wfile.write(b"data: [DONE]\n\n"); return
        if s.headers.get("origin")!="http://"+s.headers["host"]: return s.j(403,{"code":"bad_origin","message":"Ditolak"})
        if p=="/api/auth/app-login":
            # Dua toko dibedakan dengan nama alamat komputer yang sama.
            port=s.headers["host"].split(":")[1]
            if b["password"]=="sandi-dua": return s.j(200,{"accounts":[dict(token="tok2",email=b["email"],shop="dua",shopName="Toko Dua",shopUrl="http://localhost:"+port)],"needCode":[]})
            if b["password"]!="rahasia123": return s.j(401,{"code":"invalid_credentials","message":"Email atau kata sandi salah."})
            if b.get("code")!="123456": return s.j(401,{"code":"totp_needed","message":"Kode"})
            return s.j(200,{"accounts":[dict(token="tok1",email=b["email"],shop="satu",shopName="Toko Satu",shopUrl="http://127.0.0.1:"+port)],"needCode":[]})
        if p.endswith("/reveal"): return s.j(200,{"keyValue":"sk-syn-"+p.split("/")[-2]})
        s.j(200,{})
ThreadingHTTPServer(("127.0.0.1",int(sys.argv[1]) if len(sys.argv)>1 else 8099),H).serve_forever()
