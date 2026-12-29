import os, shutil
from build_delta import *
assert os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted"
work = Path.cwd()
original = work / "installed"
subprocess.run([base_installer(work),*QUIET,f"/DIR={original}"], check=True)
catalog = work / "catalog"
stage = work / "stage"
stage.mkdir()
payload = catalog / "payload"
shutil.copytree(original,payload,ignore=shutil.ignore_patterns("unins000.*"))
with (payload / "THIRD-PARTY-NOTICES.txt").open("ab") as f:
    f.write(b"patch test")
(payload / "fixture.txt").write_text("test")
(catalog / "cleanup.iss").write_text("; test")
report = prepare(original,payload,stage)
print(report["changed"])
patch = compile_setup(catalog,work,PATCH_NAME,stage)
source = original / "rile.exe"
saved = work / "spare.exe"
source.rename(saved)
try:
    source.write_bytes(b"damaged test base")
    before = inventory(original)
    refused = subprocess.run([patch,*QUIET,"/RILEUPDATE=1","/NOLAUNCH=1","/NOCLOSEAPPLICATIONS",f"/DIR={original}",f"/LOG={work/'bad.log'}"],timeout=60)
    assert refused.returncode and inventory(original)==before
    print("Rejected a damaged base without writing any application file", refused.returncode)
finally:
    saved.replace(source)
try:
    subprocess.run([patch,*QUIET,"/NOCLOSEAPPLICATIONS","/RILEUPDATE=1","/NOLAUNCH=1",f"/DIR={original}",f"/LOG={work/'test.log'}"],check=True,timeout=60)
except Exception:
    print((work/'test.log').read_text(errors='ignore')[-3800:])
    raise
assert inventory(original)==report["target"]
print("Inno patch handoff and byte verification succeeded")
