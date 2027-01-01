"""Build the x64 upgrade MSI from the verified GPUI delivery and the native CLI."""
import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import tomllib
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
WIX = "http://schemas.microsoft.com/wix/2006/wi"


def resource_fragment(desktop, work, hashes):
    """Include only the resource names and checksums verified by desktop publication."""
    root = ET.Element("Wix", xmlns=WIX)
    fragment = ET.SubElement(root, "Fragment")
    directories = {Path("."): ET.SubElement(fragment, "DirectoryRef", Id="INSTALLDIR")}
    group = ET.SubElement(fragment, "ComponentGroup", Id="DesktopResources")
    for line in (desktop / "SHA256SUMS.txt").read_text(encoding="utf-8").splitlines():
        digest, name = line.split("  ", 1)
        if name == "OpenSCP.exe":
            hashes["AppExe"] = digest
            continue
        path = Path(name)
        if path.parts[0] != "resources" or not (desktop / path).resolve().is_relative_to(desktop):
            raise ValueError(f"Unexpected desktop file {name}")
        for parent in reversed(path.parents):
            if parent not in directories:
                directories[parent] = ET.SubElement(
                    directories[parent.parent], "Directory", Id=f"D{len(directories)}", Name=parent.name)
        key = "R" + hashlib.sha256(name.encode()).hexdigest()[:32]
        component = ET.SubElement(directories[path.parent], "Component", Id=key, Guid="*", Win64="yes")
        ET.SubElement(component, "File", Id=key, Source=str(desktop / path), KeyPath="yes")
        ET.SubElement(group, "ComponentRef", Id=key)
        hashes[key] = digest
    ET.ElementTree(root).write(work / "payload.wxs", encoding="utf-8", xml_declaration=True)


def package_msi(desktop, cli, scratch, locale="en-US"):
    config = tomllib.loads((ROOT / "crates/openscp-app/Cargo.toml").read_text(encoding="utf-8"))
    version = config["package"]["version"]
    if not re.fullmatch(r"\d+\.\d+\.\d+(?:-beta\.\d+)?", version):
        raise ValueError(f"No MSI version mapping for {version}")
    if directory := os.environ.get("WIX_BIN"):
        wix = Path(directory).resolve(strict=True)
    elif candle := shutil.which("candle.exe"):
        wix = Path(candle).parent
    else:
        wix = Path(os.environ["LOCALAPPDATA"]) / "tauri/WixTools314"
    dest = ROOT / "target/release/bundle/msi"
    dest.mkdir(parents=True, exist_ok=True)
    if dest.resolve() != dest:
        raise ValueError("MSI destination must be inside the repository")
    output = dest / f"OpenSCP_{version}_x64_{locale}.msi"
    with tempfile.TemporaryDirectory(dir=scratch) as folder:
        work = Path(folder)
        def run(tool, *args):
            subprocess.run([wix / (tool + ".exe"), "-nologo", *args], cwd=work, check=True)

        hashes = {"CliExe": hashlib.sha256(cli.read_bytes()).hexdigest()}
        resource_fragment(desktop, work, hashes)
        run("candle", "-arch", "x64", f"-dVersion={version.replace('-beta.', '.')}",
            f"-dApp={desktop / 'OpenSCP.exe'}", f"-dCli={cli}",
            f"-dIcon={ROOT / 'src-tauri/icons/icon.ico'}",
            ROOT / "scripts/native-desktop.wxs", "payload.wxs")
        run("light", "-ext", "WixUIExtension", f"-cultures:{locale.lower()}",
            "-loc", ROOT / f"scripts/native-desktop.{locale}.wxl",
            "-out", output.name, "native-desktop.wixobj", "payload.wixobj")
        run("dark", "-sui", "-x", "extracted", output.name, "readback.wxs")
        actual = {p.name: hashlib.sha256(p.read_bytes()).hexdigest()
                  for p in (work / "extracted/File").iterdir() if p.is_file()}
        if "AppExe" not in hashes or actual != hashes:
            raise ValueError("MSI payload differs from the native delivery")
        package = work / output.name
        digest = hashlib.sha256(package.read_bytes()).hexdigest()
        # Create the delivery on the destination volume to inherit its integrity label.
        shutil.copyfile(package, output)
        if hashlib.sha256(output.read_bytes()).hexdigest() != digest:
            raise ValueError("MSI checksum mismatch")
        print(f"Verified {len(hashes)} MSI files\n{digest}  {output}")
    return output
