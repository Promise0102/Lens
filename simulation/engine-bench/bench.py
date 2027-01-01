from pathlib import Path
from http.server import ThreadingHTTPServer,BaseHTTPRequestHandler
from urllib.parse import urlsplit,unquote
import tempfile,os,threading,json,statistics,psutil,subprocess,time,sys,shutil,hashlib
folder=Path(__file__).resolve().parent
root=folder.parents[1]
servo=folder.parent/'browser-lab/servo-v0.9.0-x64/servo/servoshell.exe'
ui=(root/'export-1.1.7.4/棱光桌面/ui').resolve()
mock=json.loads((root/'MiFi-client/vendor/preview.json').read_text(encoding='utf8'))
bridge=subprocess.check_output(['cargo','run','--quiet','--locked','--offline','--release','--manifest-path',str(root/'rust/Cargo.toml'),'-p','lens-mifi','--example','navigation'],creationflags=subprocess.CREATE_NO_WINDOW)
inject=bridge.strip()+b'("monitor",location.origin);'
mime={'.js':'application/javascript','.html':'text/html','.css':'text/css','.woff2':'font/woff2','.ttf':'font/ttf','.jpg':'image/jpeg','.png':'image/png','.svg':'image/svg+xml'}
class Handler(BaseHTTPRequestHandler):
 def log_message(self,*a): pass
 def done(self,b,m='application/json'):
  self.send_response(200);self.send_header('Content-Type',m+'; charset=utf-8');self.send_header('Content-Length',str(len(b)))
  # The unmodified, local Vue preview uses its runtime template compiler.
  # Preserve the real page's script behaviour, confining network traffic to the fixture.
  vue=" 'unsafe-eval'" if self.server.wifi else ''
  self.send_header('Content-Security-Policy',"default-src 'self'; object-src 'none'; img-src 'self' data:; script-src 'self' 'unsafe-inline'"+vue+"; style-src 'self' 'unsafe-inline'; media-src 'none'; connect-src 'self'")
  self.end_headers()
  try:self.wfile.write(b)
  except (BrokenPipeError,ConnectionResetError):pass
 def do_POST(self):
  if self.path!='/__stats': return self.send_error(403)
  n=int(self.headers.get('Content-Length','0'))
  if not 0<n<8192:return self.send_error(400)
  self.server.result['probe'].append(json.loads(self.rfile.read(n)))
  self.done(b'{}')
 def do_GET(self):
  p=unquote(urlsplit(self.path).path);ext=Path(p).suffix
  self.server.result['requests']+=1
  if p=='/__probe.js':return self.done((folder/'probe.js').read_bytes(),mime['.js'])
  if p=='/__nav.js':return self.done(inject,mime['.js'])
  if self.server.wifi and p in mock:b=mock[p].encode()
  elif not self.server.wifi:
   leaf=(ui/p.lstrip('/')).resolve()
   if not leaf.is_relative_to(ui) or not leaf.is_file():return self.send_error(404)
   b=leaf.read_bytes()
  else:return self.send_error(404)
  if p in ('/index.html','/'):
   b=b.replace(b'<head>',b'<head><script src="/__probe.js"></script>',1)
   if p=='/':b=b.replace(b'</body>',b'<script defer src="/__nav.js"></script></body>')
   ext='.html'
  self.done(b,mime.get(ext,'application/json'))
def one(engine,wifi):
 name=engine+('-wifi' if wifi else '-desktop')
 d=Path(tempfile.mkdtemp(prefix=name,dir=folder))
 out={'name':name,'probe':[],'requests':0,'samples':[]}
 server=ThreadingHTTPServer(('127.0.0.1',0),Handler);server.result=out;server.wifi=wifi
 threading.Thread(target=server.serve_forever,daemon=True).start()
 url='http://127.0.0.1:%s/'%server.server_port+('' if wifi else 'index.html')
 width,height=('450','555') if wifi else ('1440','816')
 args=[str(servo),'--headless','--device-pixel-ratio=1.0','--window-size='+width+'x'+height,'--config-dir='+str(d),url] if engine=='servo' else [str(folder/'EdgeHost.exe'),url,str(d),width,height]
 env={k:v for k,v in os.environ.items() if not k.lower().endswith('_proxy')}
 if engine=='servo':env.update(APPDATA=str(d),LOCALAPPDATA=str(d))
 with open(folder/(name+'.log'),'wb') as log:
  t=time.perf_counter()
  proc=subprocess.Popen(args,cwd=Path(args[0]).parent,stdout=log,stderr=subprocess.STDOUT,env=env,creationflags=subprocess.CREATE_NO_WINDOW)
  try:
   for tm in (5,7,9,11):
    if proc.poll()!=None:break
    time.sleep(max(0,t+tm-time.perf_counter()))
    if proc.poll()!=None:break
    parent=psutil.Process(proc.pid);counts=[]
    for pp in [parent]+parent.children(recursive=True):
     try:
      m=pp.memory_full_info();counts.append([m.uss,m.private,m.rss])
     except (psutil.AccessDenied,psutil.NoSuchProcess):pass
    out['samples'].append([tm,len(counts)]+[round(sum(col)/1048576,2) for col in zip(*counts)])
   if out['samples']:out['medianMiB']=dict(zip(('uss','commit','rss'),[round(statistics.median(c),2) for c in list(zip(*out['samples']))[2:]]))
   out['exitBeforeEnd']=proc.poll()
  finally:
   if proc.poll()==None:
    if engine=='servo':proc.terminate()
    try:proc.wait(6)
    except subprocess.TimeoutExpired:proc.kill();proc.wait(4)
   server.shutdown();server.server_close()
 for suffix in ('.version','.error'):
  file=Path(str(d)+suffix)
  if file.exists():out[suffix[1:]]=file.read_text(encoding='utf8');file.unlink()
 if d.resolve().parent==folder and d.name.startswith(name):shutil.rmtree(d,ignore_errors=True)
 print(json.dumps(out,ensure_ascii=False),flush=True)
 return out
if __name__=='__main__':
 total=[]
 for i in range(int(sys.argv[1]) if len(sys.argv)>1 else 1):
  for case in (False,True):
   for browser in (('servo','edge') if i%2==0 else ('edge','servo')):
    total.append(one(browser,case))
    (folder/'results.json').write_text(json.dumps(total,indent=2),encoding='utf8')
