"""Deploy the opt-in Lanzhou runtime test to the explicitly selected retail install.

Uses the existing archive ledger. Does not modify packages, saves or the EXE.
This is not the SDK/SCMOD installer contract and must not ship as that contract.
"""
import hashlib
import importlib.util
import json
from pathlib import Path
import subprocess


def sha(path):
    digest=hashlib.sha256()
    with path.open('rb') as handle:
        for block in iter(lambda:handle.read(1024*1024),b''):digest.update(block)
    return digest.hexdigest()


def main():
    root=Path(__file__).resolve().parents[3]
    output=root/'tmp/map-shared-runtime-20261209'
    game=Path('D:/real-ea/SimCity')
    directory=game/'SimCity'
    result=subprocess.run(['powershell','-NoProfile','-Command',
        '@(Get-Process SimCity -ErrorAction SilentlyContinue).Count'],capture_output=True,text=True,check=True)
    if result.stdout.strip()!='0':raise ValueError('Close SimCity before deployment')
    dll=output/'d3d9.dll'
    if not dll.is_file():raise ValueError('Build the runtime before deployment')
    targets=['d3d9.dll','OpenSCP-map-runtime.ini']
    if any((directory/name).exists() for name in targets):
        raise ValueError('Existing runtime or proxy requires explicit archive identity review')
    exe=directory/'SimCity.exe';before_exe=sha(exe)
    map_path=game/'SimCityData/OpenSCP_a1318e4031d595a5383dddb327f886924c19a80fe868fbb48ca8ecb6c3aec4bf.package'
    if sha(map_path)!='a1318e4031d595a5383dddb327f886924c19a80fe868fbb48ca8ecb6c3aec4bf':
        raise ValueError('Expected the user-tested s2 map package')
    before_packages={p.name:sha(p) for p in (game/'SimCityData').glob('*.package')}
    config=output/'OpenSCP-map-runtime.ini'
    config.write_text('[runtime]\nlog='+str(output/'runtime.log')+'\n[map]\nenvironment=0xd818b3a4\nwidth=8192\n',encoding='utf-8')
    spec=importlib.util.spec_from_file_location('archive_tool',root/'scripts/archive_test_package.py')
    archive=importlib.util.module_from_spec(spec);spec.loader.exec_module(archive)
    archive.GAME_DATA=str(directory);archive.ARCHIVE=str(game/'test-archive')
    archive.MANIFEST=str(game/'test-archive/MANIFEST.md')
    installed=[]
    try:
        for source in (config,dll):
            archive.cmd_deploy(str(source));installed.append(source.name)
            if sha(directory/source.name)!=sha(source):raise ValueError('Runtime readback mismatch')
        if sha(exe)!=before_exe:raise ValueError('EXE changed during deployment')
        after_packages={p.name:sha(p) for p in (game/'SimCityData').glob('*.package')}
        if after_packages!=before_packages:raise ValueError('Package set changed during deployment')
    except Exception:
        for name in reversed(installed):
            if (directory/name).exists():archive.cmd_archive(name)
        raise
    receipt={'directory':str(directory),'files':{name:sha(directory/name) for name in targets},
             'exeUnchanged':before_exe,'packagesUnchanged':before_packages,
             'environment':'0xd818b3a4','mapWidth':8192,
             'status':'experimental shared runtime; awaiting user cold-start and disposable-city acceptance',
             'log':str(output/'runtime.log')}
    (output/'deployment.json').write_text(json.dumps(receipt,ensure_ascii=False,indent=2),encoding='utf-8')
    archive.append_manifest(['', '2026-12-09 shared map runtime test: actual destination '+str(directory)+
        ' (EXE directory, not SimCityData). d3d9.dll SHA-256 '+receipt['files']['d3d9.dll']+
        '; disk EXE unchanged '+before_exe+'; all 22 package hashes unchanged; runtime acceptance pending.'])
    print(json.dumps({k:v for k,v in receipt.items() if k!='packagesUnchanged'},ensure_ascii=False,indent=2))


if __name__=='__main__':main()
