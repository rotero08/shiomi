"""Puts the finished programs into packages: for Debian and Ubuntu, for Fedora and openSUSE, for Arch, as an AppImage and as
a Flatpak. All of them bring the same programs. It runs inside the system of the Containerfile beside it (../build.sh calls it).

Usage: python3 -I make.py PROJECT PROGRAMS LICENCES APPIMAGE-RUNTIME OUT
"""

import gzip
import hashlib
import os
import pathlib
import re
import shutil
import subprocess
import sys
import time

PROJECT, BUILT, LICENCES, RUNTIME, OUT = map(pathlib.Path, sys.argv[1:])
ID = "io.github.shiorin.Shiomi"
PAGE = "https://shiomi.delfost.workers.dev"
# Where newer packages come from. This address stands in packages that people have installed, so it must stay.
SOURCE = PAGE + "/linux"
KEY = PROJECT / "packaging/linux/packages/shiomi.asc"
SHORT = "Makes the games that you play bigger and sharper"
LONG = "Shiomi makes visual novels and other drawn games fill your screen, with clear lines and letters. Press one key, and play on."
MAKER = "delfostdev <45806562+delfostdev@users.noreply.github.com>"
PROGRAMS = ("shiomi", "shiocore-screen")
VERSION = re.search(r'^version = "(.+?)"', (PROJECT / "Cargo.toml").read_text(), re.MULTILINE).group(1)
# The date of the programs, not of now, so the same programs give the same packages again.
MOMENT = int(os.environ.get("SOURCE_DATE_EPOCH", max(int((BUILT / name).stat().st_mtime) for name in PROGRAMS)))
# A newer build of the same version has to count as newer, otherwise the system would not install it.
BUILD = time.strftime("%Y%m%d%H%M", time.gmtime(MOMENT))
WORK = pathlib.Path("/work")  # in the container, which is gone afterwards


def run(*words, **more):
    subprocess.run([str(word) for word in words], check=True, env={**os.environ, "SOURCE_DATE_EPOCH": str(MOMENT)}, **more)


def put(target, content, rights=0o644):
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(content if isinstance(content, bytes) else content.encode())
    target.chmod(rights)


def fill(top, own_libraries):
    """The programs, the entry for the menu, icons and licences below `top`. The system's own libraries are used if it has them."""
    for name in PROGRAMS:
        put(top / "lib/shiomi" / name, (BUILT / name).read_bytes(), 0o755)
    texts = [(PROJECT / "LICENSE", "GPL-3.0.txt"), (PROJECT / "crates/look/fonts/OFL.txt", "OFL.txt"), (LICENCES, "THIRD-PARTY.txt")]
    if own_libraries:
        for library in (BUILT / "lib").glob("*.so.*"):
            put(top / "lib/shiomi/lib" / library.name, library.read_bytes())
        texts += [(text, text.name) for text in (BUILT / "lib").glob("*.txt")]
    for source, name in texts:
        put(top / "share/licenses/shiomi" / name, source.read_bytes())
    desktop = PROJECT / "crates/shiomi/desktop"
    put(top / f"share/applications/{ID}.desktop", (desktop / f"{ID}.desktop").read_bytes())
    put(top / f"share/metainfo/{ID}.metainfo.xml", (desktop / f"{ID}.metainfo.xml").read_bytes())
    for kind in ("", "-tray"):
        put(top / f"share/icons/hicolor/scalable/apps/{ID}{kind}.svg", (PROJECT / f"crates/shiomi/icons/{ID}{kind}.svg").read_bytes())
    # Some menus draw no SVG, and one that runs already may only find a new icon in the old folder for pictures.
    for picture in (PROJECT / "crates/shiomi/icons/linux").glob("*.png"):
        put(top / f"share/icons/hicolor/{picture.stem}x{picture.stem}/apps/{ID}.png", picture.read_bytes())
    put(top / f"share/pixmaps/{ID}.png", (PROJECT / "crates/shiomi/icons/linux/128.png").read_bytes())


def link_programs(top):
    """The names that a terminal knows."""
    (top / "bin").mkdir()
    for name in PROGRAMS:
        (top / "bin" / name).symlink_to(f"../lib/shiomi/{name}")


def same_time(top):
    for path in [top, *top.rglob("*")]:
        if path.is_dir() and not path.is_symlink():
            path.chmod(0o755)
        os.utime(path, (MOMENT, MOMENT), follow_symlinks=False)


def size(top):
    return sum(path.stat().st_size for path in top.rglob("*") if path.is_file() and not path.is_symlink())


def debian(root, out):
    top = WORK / "debian"
    shutil.copytree(root, top, symlinks=True)
    put(top / "usr/share/doc/shiomi/copyright", f"""Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: Shiomi
Source: https://github.com/delfostdev/shiomi

Files: *
Copyright: the makers of Shiomi
License: GPL-3
 The whole text stands in /usr/share/common-licenses/GPL-3. The work of others in it stands in /usr/share/licenses/shiomi.
""")
    # With these two files the system finds newer versions of Shiomi together with all its other updates.
    put(top / "usr/share/keyrings/shiomi.asc", KEY.read_bytes())
    put(top / "etc/apt/sources.list.d/shiomi.sources", f"""# Newer versions of Shiomi. It came with the package, and goes with it.
Types: deb
URIs: {SOURCE}/deb
Suites: stable
Components: main
Architectures: amd64
Signed-By: /usr/share/keyrings/shiomi.asc
""")
    needs = "libc6 (>= 2.30), libgcc-s1, libxcb1, libxkbcommon0 (>= 1.0), libxkbcommon-x11-0 (>= 1.0), libegl1, libgles2, libwayland-client0, libwayland-egl1, libwayland-server0, libx11-6, libvulkan1, mesa-vulkan-drivers | vulkan-icd, fontconfig, systemd, xdg-utils"
    put(top / "DEBIAN/control", f"""Package: shiomi
Version: {VERSION}-{BUILD}
Architecture: amd64
Maintainer: {MAKER}
Installed-Size: {size(top) // 1024}
Depends: {needs}
Recommends: xwayland, xdg-user-dirs
Section: games
Priority: optional
Homepage: {PAGE}
Description: {SHORT}
 {LONG}
""")
    same_time(top)
    run("dpkg-deb", "--root-owner-group", "-Zxz", "--build", top, out)


def red_hat(root, out):
    top, tree = WORK / "rpm", WORK / "rpm-root"
    shutil.copytree(root, tree, symlinks=True)
    put(tree / "usr/share/shiomi/shiomi.asc", KEY.read_bytes())
    put(tree / "usr/share/shiomi/shiomi.repo", f"""# Newer versions of Shiomi. It came with the package, and goes with it.
[shiomi]
name=Shiomi
baseurl={SOURCE}/rpm
enabled=1
autorefresh=1
type=rpm-md
gpgcheck=1
gpgkey=file:///usr/share/shiomi/shiomi.asc
skip_if_unavailable=1
""")
    same_time(tree)
    # The libraries that the programs open while they run. rpm finds the others by itself.
    opened = "\n".join(f"Requires: {name}()(64bit)" for name in (
        "libEGL.so.1", "libGLESv2.so.2", "libwayland-client.so.0", "libwayland-egl.so.1", "libwayland-server.so.0", "libX11.so.6", "libvulkan.so.1"))
    put(top / "shiomi.spec", f"""%global debug_package %{{nil}}
%global __os_install_post %{{nil}}
%global _build_id_links none
Name: shiomi
Version: {VERSION}
Release: {BUILD}
Summary: {SHORT}
License: GPL-3.0-only
URL: {PAGE}
Packager: {MAKER}
{opened}
Requires: fontconfig
Requires: systemd
Requires: xdg-utils
Recommends: xdg-user-dirs
Recommends: (xorg-x11-server-Xwayland or xwayland)
%description
{LONG}
%install
cp -a {tree}/. %{{buildroot}}/
%post
# Fedora and openSUSE keep their update sources in different folders. Only at the first time: who removed it later wants that.
if [ "$1" = 1 ]; then
  for folder in /etc/zypp/repos.d /etc/yum.repos.d; do
    if [ -d "$folder" ]; then cp /usr/share/shiomi/shiomi.repo "$folder/shiomi.repo"; break; fi
  done
fi
:
%postun
if [ "$1" = 0 ]; then rm -f /etc/zypp/repos.d/shiomi.repo /etc/yum.repos.d/shiomi.repo; fi
:
%files
/usr/share/shiomi
/usr/bin/shiomi
/usr/bin/shiocore-screen
/usr/lib/shiomi
/usr/share/applications/{ID}.desktop
/usr/share/icons/hicolor/scalable/apps/{ID}*.svg
/usr/share/icons/hicolor/*/apps/{ID}.png
/usr/share/pixmaps/{ID}.png
/usr/share/metainfo/{ID}.metainfo.xml
%license /usr/share/licenses/shiomi
""")
    words = ["use_source_date_epoch_as_buildtime 1", "clamp_mtime_to_source_date_epoch 1", "_buildhost shiomi", "_binary_payload w19.zstdio"]
    run("rpmbuild", "-bb", "--quiet", "--target", "x86_64", "--define", f"_topdir {top}", *[part for word in words for part in ("--define", word)], top / "shiomi.spec")
    (made,) = (top / "RPMS").rglob("*.rpm")
    shutil.copyfile(made, out)


def arch(root, out):
    top = WORK / "arch"
    shutil.copytree(root, top, symlinks=True)
    needs = "glibc libgcc libglvnd libxkbcommon libxkbcommon-x11 libxcb libx11 wayland vulkan-icd-loader vulkan-driver opengl-driver xorg-xwayland fontconfig systemd xdg-utils xdg-user-dirs".split()
    about = [("pkgname", "shiomi"), ("pkgbase", "shiomi"), ("xdata", "pkgtype=pkg"), ("pkgver", f"{VERSION}-{BUILD}"), ("pkgdesc", SHORT), ("url", PAGE),
             ("builddate", MOMENT), ("packager", MAKER), ("size", size(top)), ("arch", "x86_64"), ("license", "GPL-3.0-only")]
    about += [("depend", name) for name in needs]
    about += [("optdepend", "kwin: the big picture stays while another program is in front (Plasma 6.5 or newer)")]
    put(top / ".PKGINFO", "".join(f"{name} = {value}\n" for name, value in about))
    same_time(top)
    # Our entry for the menu comes last. A menu that sees it looks for the icon at once, and may never look again.
    menu = f"usr/share/applications/{ID}.desktop"
    names = [".PKGINFO", *sorted(str(path.relative_to(top)) for path in [top / "usr", *(top / "usr").rglob("*")] if not str(path).endswith(menu)), menu]
    owner = ["--uid", "0", "--gid", "0", "--uname", "root", "--gname", "root"]
    listed = subprocess.run(["bsdtar", "-cf", "-", "--no-recursion", "--format=mtree", "--options=!all,use-set,type,uid,gid,mode,time,size,sha256,link", *owner, *names], cwd=top, check=True, stdout=subprocess.PIPE)
    put(top / ".MTREE", gzip.compress(listed.stdout, 9, mtime=0))
    os.utime(top / ".MTREE", (MOMENT, MOMENT))
    run("bsdtar", "-cf", WORK / "arch.tar", "--no-recursion", "--no-fflags", *owner, ".MTREE", *names, cwd=top)
    run("zstd", "-q", "-19", "-f", WORK / "arch.tar", "-o", out)


def appimage(out):
    top = WORK / "AppDir"
    fill(top / "usr", own_libraries=True)
    link_programs(top / "usr")
    put(top / "usr/share/licenses/shiomi/AppImage-runtime.txt", (PROJECT / "packaging/linux/packages/AppImage-runtime.txt").read_bytes())
    (top / "AppRun").symlink_to("usr/lib/shiomi/shiomi")
    (top / f"{ID}.desktop").symlink_to(f"usr/share/applications/{ID}.desktop")
    (top / f"{ID}.svg").symlink_to(f"usr/share/icons/hicolor/scalable/apps/{ID}.svg")
    (top / ".DirIcon").symlink_to(f"{ID}.svg")
    same_time(top)
    packed = WORK / "AppDir.squashfs"
    # Without the word for the dates: the tool takes them from SOURCE_DATE_EPOCH.
    run("mksquashfs", top, packed, "-root-owned", "-noappend", "-no-xattrs", "-comp", "zstd", "-Xcompression-level", "19", "-quiet", "-no-progress")
    put(out, RUNTIME.read_bytes() + packed.read_bytes(), 0o755)


def flatpak(out):
    top, store = WORK / "flatpak", WORK / "store"
    # Flatpak's own command for this part wants to have the whole kit for developers.
    put(top / "metadata", f"""[Application]
name={ID}
runtime=org.freedesktop.Platform/x86_64/26.08
sdk=org.freedesktop.Sdk/x86_64/26.08
command=shiomi

[Session Bus Policy]
org.freedesktop.Flatpak=talk
""")
    fill(top / "files", own_libraries=True)
    put(top / "files/bin/shiomi", (PROJECT / "packaging/linux/packages/flatpak.sh").read_bytes(), 0o755)
    for kind in ("applications", "icons", "metainfo"):
        shutil.copytree(top / "files/share" / kind, top / "export/share" / kind)
    same_time(top)
    moment = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(MOMENT))
    run("flatpak", "build-export", "--disable-sandbox", "--arch=x86_64", f"--timestamp={moment}", f"--subject=Shiomi {VERSION}", store, top, "stable")
    run("flatpak", "build-bundle", "--arch=x86_64", "--runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo", store, out, ID, "stable")


def main():
    root = WORK / "root"
    fill(root / "usr", own_libraries=False)
    link_programs(root / "usr")
    same_time(root)
    debian(root, OUT / "Shiomi-Debian-Ubuntu.deb")
    red_hat(root, OUT / "Shiomi-Fedora-openSUSE.rpm")
    arch(root, OUT / "Shiomi-Arch.pkg.tar.zst")
    appimage(OUT / "Shiomi.AppImage")
    flatpak(OUT / "Shiomi.flatpak")
    for file in sorted(OUT.glob("Shiomi*")):
        print(f"{file.stat().st_size:>12,}  {hashlib.sha256(file.read_bytes()).hexdigest()}  {file.name}")


main()
