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
make_delta(original/"rile-desktop.exe",original/"rile.exe",stage/"pe.probe")
print("PE roundtrip bytes", (stage/"pe.probe").stat().st_size)
report = prepare(original,payload,stage)
print(report["changed"])
patch = compile_setup(catalog,work,PATCH_NAME,stage)
try:
    subprocess.run([patch,*QUIET,"/NOCLOSEAPPLICATIONS","/RILEUPDATE=1","/NOLAUNCH=1",f"/DIR={original}",f"/LOG={work/'test.log'}"],check=True,timeout=60)
except Exception:
    print((work/'test.log').read_text(errors='ignore')[-3800:])
    raise
assert inventory(original)==report["target"]
print("Inno patch handoff and byte verification succeeded")
