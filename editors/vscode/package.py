#!/usr/bin/env python3
"""Packages the extension as a .vsix, with the launcher and debug library for
each platform built so far.

    python3 editors/vscode/package.py [--profile release] [--out FILE] [--pre-release]

Run from the repository's root after building them, for example
`cargo build --release -p auxtools-cli -p debug_server` with
`--target i686-pc-windows-msvc` and `--target i686-unknown-linux-gnu`. A platform
whose files aren't built is left out, with a warning.

A .vsix is a zip: the extension under `extension/`, a manifest and a list of
content types. This writes it directly, so there's nothing to install.

Every file in this directory is packaged, apart from the names in NOT_PACKAGED.
"""

import argparse
from collections import namedtuple
import fnmatch
import json
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path
from xml.sax.saxutils import escape

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent

Platform = namedtuple("Platform", ["name", "target", "binaries"])
PackageFile = namedtuple("PackageFile", ["data", "executable"])

PLATFORMS = [
	Platform("win32", "i686-pc-windows-msvc", ["auxtools.exe", "debug_server.dll"]),
	Platform("linux", "i686-unknown-linux-gnu", ["auxtools", "libdebug_server.so"]),
]

NOT_PACKAGED = ["*.test.js", "package.py", "*.vsix", ".*"]


def extension_files():
	"""The files of this directory that are packaged, by their path from it.
	`bin` is left to the platforms' programs, which come from `target/`."""
	found = []
	for path in sorted(HERE.rglob("*")):
		parts = path.relative_to(HERE).parts
		if parts[0] == "bin" or any(fnmatch.fnmatch(part, pattern) for part in parts for pattern in NOT_PACKAGED):
			continue
		if path.is_file():
			found.append("/".join(parts))
	return found


def manifest(package, pre_release=False):
	pre_release_property = '\n\t\t\t<Property Id="Microsoft.VisualStudio.Code.PreRelease" Value="true" />' if pre_release else ""
	return f"""<?xml version="1.0" encoding="utf-8"?>
<PackageManifest Version="2.0.0" xmlns="http://schemas.microsoft.com/developer/vsx-schema/2011" xmlns:d="http://schemas.microsoft.com/developer/vsx-schema-design/2011">
	<Metadata>
		<Identity Language="en-US" Id="{escape(package["name"])}" Version="{escape(package["version"])}" Publisher="{escape(package["publisher"])}" />
		<DisplayName>{escape(package["displayName"])}</DisplayName>
		<Description xml:space="preserve">{escape(package["description"])}</Description>
		<Tags>{escape(",".join(package.get("keywords", [])))}</Tags>
		<Categories>{escape(",".join(package.get("categories", [])))}</Categories>
		<GalleryFlags>Public</GalleryFlags>
		<Properties>
			<Property Id="Microsoft.VisualStudio.Code.Engine" Value="{escape(package["engines"]["vscode"])}" />
			<Property Id="Microsoft.VisualStudio.Code.ExtensionKind" Value="workspace" />{pre_release_property}
		</Properties>
	</Metadata>
	<Installation>
		<InstallationTarget Id="Microsoft.VisualStudio.Code" />
	</Installation>
	<Dependencies />
	<Assets>
		<Asset Type="Microsoft.VisualStudio.Code.Manifest" Path="extension/package.json" Addressable="true" />
		<Asset Type="Microsoft.VisualStudio.Services.Content.Details" Path="extension/README.md" Addressable="true" />
	</Assets>
</PackageManifest>
"""


def content_types(paths):
	defaults = {".json": "application/json", ".js": "application/javascript", ".md": "text/markdown", ".vsixmanifest": "text/xml"}
	lines = ['<?xml version="1.0" encoding="utf-8"?>', '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">']
	for extension, kind in defaults.items():
		lines.append(f'\t<Default Extension="{extension}" ContentType="{kind}" />')
	for path in paths:
		if Path(path).suffix not in defaults:
			lines.append(f'\t<Override PartName="/{escape(path)}" ContentType="application/octet-stream" />')
	lines.append("</Types>")
	return "\n".join(lines) + "\n"


def stripped(path):
	"""An ELF file without its debug info (the release profile keeps it), when
	there's a `strip` to do it"""
	if shutil.which("strip") is None or path.suffix in (".exe", ".dll"):
		return path.read_bytes()
	with tempfile.TemporaryDirectory() as tmp:
		out = Path(tmp) / path.name
		subprocess.run(["strip", "--strip-debug", "-o", str(out), str(path)], check=True)
		return out.read_bytes()


def add(archive, name, data, executable=False):
	info = zipfile.ZipInfo(name, date_time=(2026, 1, 1, 0, 0, 0))
	info.compress_type = zipfile.ZIP_DEFLATED
	info.external_attr = (0o100755 if executable else 0o100644) << 16
	archive.writestr(info, data)


def cargo_version():
	"""The version the launcher and the debug library are built as: the
	workspace's, in the root Cargo.toml"""
	manifest = (ROOT / "Cargo.toml").read_text()
	section = re.search(r"^\[workspace\.package\]$(.*?)(?=^\[|\Z)", manifest, re.M | re.S)
	version = section and re.search(r'^version\s*=\s*"([^"]+)"', section.group(1), re.M)
	if not version:
		sys.exit("Cargo.toml has no version under [workspace.package]")
	return version.group(1)


def main():
	parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
	parser.add_argument("--profile", default="release", help="the cargo profile the binaries were built with")
	parser.add_argument("--out", help="output .vsix path (default: NAME-VERSION.vsix in the current directory)")
	parser.add_argument("--pre-release", action="store_true", help="mark the package as a pre-release for the VS Code Marketplace")
	args = parser.parse_args()

	package = json.loads((HERE / "package.json").read_text())
	if package["version"] != cargo_version():
		sys.exit(f'package.json\'s version is {package["version"]}, and Cargo.toml\'s is {cargo_version()}: they go together')
	out = Path(args.out) if args.out else Path(f'{package["name"]}-{package["version"]}.vsix')

	files = {}
	for name in extension_files():
		files[f"extension/{name}"] = PackageFile((HERE / name).read_bytes(), executable=False)
	for name in ["package.json", "README.md", "LICENSE", package["main"]]:
		if f"extension/{Path(name).as_posix()}" not in files:
			sys.exit(f"{HERE / name} is missing or left out of the package by NOT_PACKAGED")

	platforms = 0
	for platform in PLATFORMS:
		built = [ROOT / "target" / platform.target / args.profile / binary for binary in platform.binaries]
		missing = [str(path) for path in built if not path.is_file()]
		if missing:
			print(f"warning: omitting {platform.name} due to missing binaries: {', '.join(missing)}", file=sys.stderr)
			continue
		for path in built:
			files[f"extension/bin/{platform.name}/{path.name}"] = PackageFile(stripped(path), executable=True)
		platforms += 1

	if platforms == 0:
		sys.exit("no platform binaries found, so build a target before packaging")

	with zipfile.ZipFile(out, "w") as archive:
		add(archive, "extension.vsixmanifest", manifest(package, args.pre_release))
		add(archive, "[Content_Types].xml", content_types(list(files) + ["extension.vsixmanifest"]))
		for name, entry in sorted(files.items()):
			add(archive, name, entry.data, entry.executable)
	print(f"wrote {out} ({platforms} platform{'s' if platforms != 1 else ''})")


if __name__ == "__main__":
	main()
