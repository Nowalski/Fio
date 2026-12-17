"""Build an isolated Apple Silicon Quartz dependency prefix, not Fio or a release."""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import tarfile

from build_media_spine import (
    DEPLOYMENT, EXTRA_OPTIONS, ORIGINS, PROFILE, describe_libs, dylib_names, fetch,
    hashed, inspected_archive, native_files, native_guard, need, query, safe_dir, tool,
)
from verify_source_profile import meson_flags, required_record, text_file, unique

ORDER = (
    "libffi", "pcre2", "libpng", "pixman", "glib", "freetype", "fribidi",
    "harfbuzz", "cairo", "pango", "gdk-pixbuf", "libepoxy",
)
DEFAULT_THROUGH = ORDER[-1]
FULL_GTK = ("libxml2", "dbus", "at-spi2-core", "gsettings-desktop-schemas", "gtk+3")
ORDER = (*ORDER, *FULL_GTK)
URLS = ORIGINS | {
    "cairographics.org", "download.gnome.org", "downloads.sourceforge.net",
    # Official SourceForge rotate URLs use a stable allowlist, not a hostname wildcard.
    "sourceforge.net", "netix.dl.sourceforge.net", "pilotfiber.dl.sourceforge.net",
    "dbus.freedesktop.org",
    "master.dl.sourceforge.net", "phoenixnap.dl.sourceforge.net",
}
PROXY = {
    "name": "proxy-libintl",
    "version": "0.5",
    "role": "core-source",
    "archive": "proxy-libintl-0.5.tar.gz",
    "url": "https://codeload.github.com/frida/proxy-libintl/tar.gz/refs/tags/0.5",
    "sha256": "f7a1cbd7579baaf575c66f9d99fb6295e9b0684a28b095967cfda17857595303",
    "digest_reference": "GLib 2.90.2/subprojects/proxy-libintl.wrap",
    "notice_candidates": ["COPYING"],
    "meson_options": {},
}
EXTRA_PINS = (
    {
        "name": "libxml2", "version": "2.15.4", "role": "core-source",
        "archive": "libxml2-2.15.4.tar.xz",
        "url": "https://download.gnome.org/sources/libxml2/2.15/libxml2-2.15.4.tar.xz",
        "sha256": "98087fd181d9070724f3fbc65c7377db03038eb92bd882374daff44940138821",
        "digest_reference": "https://download.gnome.org/sources/libxml2/2.15/libxml2-2.15.4.sha256sum",
        # libxml2's tar lists COPYING through Copyright (the authoritative regular file).
        "notice_candidates": ["Copyright"], "meson_options": {},
    },
    {
        "name": "dbus", "version": "1.16.6", "role": "core-source",
        "archive": "dbus-1.16.6.tar.xz",
        "url": "https://dbus.freedesktop.org/releases/dbus/dbus-1.16.6.tar.xz",
        "sha256": "b22886548ec21a2a8347b47f32f0b97ec911c4cac86c421dc1e9ac52ed4d354a",
        "digest_reference": "https://dbus.freedesktop.org/releases/dbus/dbus-1.16.6.tar.xz.sha256sum",
        "notice_candidates": ["COPYING"], "meson_options": {},
    },
)
# Upstream backports for macOS keyboard/window focus. GCC/Clang warning
# suppression is not a substitute for either source fix.
GTK_FOCUS = {
    "gtk3-focus-open": {
        "version": "f80b61d6c8d6de0ce80c29052590c359a7f4b465",
        "archive": "gtk3-macos-focus-open-f80b61d.patch",
        "url": "https://github.com/GNOME/gtk/commit/f80b61d6c8d6de0ce80c29052590c359a7f4b465.patch?full_index=1",
        "sha256": "5f9e57e0824e35fdf78c3c388e084a840909c0d4c760e7fec69d99b2326a37fd",
    },
    "gtk3-focus-close": {
        "version": "9667dc9166513ba0e99043920cf80562f8a8b926",
        "archive": "gtk3-macos-focus-close-9667dc9.patch",
        "url": "https://github.com/GNOME/gtk/commit/9667dc9166513ba0e99043920cf80562f8a8b926.patch?full_index=1",
        "sha256": "3fc4ea96f8be403233421953da572744e4806d76cc2b1ec2d18af79ddc7f8030",
    },
}
STAGE_OPTIONS = {
    "pixman": {
        "a64-neon": "enabled", "tests": "disabled", "demos": "disabled", "gtk": "disabled",
    },
    "glib": {
        "dtrace": "disabled", "systemtap": "disabled", "sysprof": "disabled",
        "man-pages": "disabled", "documentation": "false", "file_monitor_backend": "kqueue",
    },
    "cairo": {
        "dwrite": "disabled", "xlib-xcb": "disabled", "zlib": "enabled",
        "gtk2-utils": "disabled", "spectre": "disabled", "symbol-lookup": "disabled",
        "lzo": "disabled", "gtk_doc": "false",
    },
    "pango": {
        "freetype": "disabled", "documentation": "false", "man-pages": "false",
        "sysprof": "disabled",
    },
    "gdk-pixbuf": {
        "gif": "disabled", "android": "disabled", "others": "disabled", "thumbnailer": "disabled",
        "gio_sniffing": "false", "legacy_xpm": "disabled", "documentation": "false",
        "installed_tests": "false", "man": "false",
    },
    "dbus": {
        "message_bus": "false", "tools": "false", "modular_tests": "disabled",
        "intrusive_tests": "false", "installed_tests": "false", "x11_autolaunch": "disabled",
        "launchd": "disabled", "systemd": "disabled", "user_session": "false",
        "traditional_activation": "false", "xml_docs": "disabled", "doxygen_docs": "disabled",
    },
    "at-spi2-core": {
        "x11": "disabled", "dbus_glib": "disabled", "atk_only": "false",
        "gtk2_atk_adaptor": "false", "introspection": "disabled", "docs": "false",
        "default_bus": "dbus-daemon", "use_systemd": "false",
    },
    "gtk+3": {
        "builtin_immodules": "all", "print_backends": "file", "colord": "no",
        "tracker3": "false", "cloudproviders": "false", "profiler": "false",
    },
    "gsettings-desktop-schemas": {"introspection": "false"},
}
AUTO_OPTIONS = {
    "pcre2": ("--disable-jit", "--disable-pcre2-16", "--disable-pcre2-32",
              "--disable-pcre2grep-jit", "--disable-pcre2grep-callout"),
    "libffi": ("--disable-docs", "--disable-multi-os-directory"),
    "libpng": ("--disable-tests", "--disable-tools"),
    "libxml2": ("--without-python", "--without-icu", "--without-http", "--without-modules",
                "--without-zlib", "--without-readline"),
}
LIBRARIES = {
    "libffi": ("libffi",),
    "pcre2": ("libpcre2-8",),
    "libpng": ("libpng16",),
    "pixman": ("libpixman-1",),
    "glib": ("libglib-2.0", "libgobject-2.0", "libgio-2.0", "libgmodule-2.0", "libintl"),
    "freetype": ("libfreetype",),
    "fribidi": ("libfribidi",),
    "harfbuzz": ("libharfbuzz",),
    "cairo": ("libcairo", "libcairo-gobject"),
    "pango": ("libpango-1.0", "libpangocairo-1.0"),
    "gdk-pixbuf": ("libgdk_pixbuf-2.0",),
    "libepoxy": ("libepoxy",),
    "libxml2": ("libxml2",),
    "dbus": ("libdbus-1",),
    "at-spi2-core": ("libatk-1.0",),
    "gsettings-desktop-schemas": (),
    "gtk+3": ("libgdk-3", "libgtk-3"),
}
STATUS = "quartz-prerequisites-only-not-a-distributable"

# Deliberately send generated pixels through Quartz, CoreText, Cairo's PNG writer
# and the built-in GdkPixbuf reader. This requires no desktop/GTK session or media.
SMOKE = r"""
#include <cairo-quartz.h>
#include <gdk-pixbuf/gdk-pixbuf.h>
#include <pango/pangocairo.h>
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc != 2) return 1;
    PangoFontMap *fm = pango_cairo_font_map_get_default();
    const char *backend = fm ? G_OBJECT_TYPE_NAME(fm) : "";
    if (!strstr(backend, "CoreText")) return 2;
    cairo_surface_t *surface = cairo_quartz_surface_create(CAIRO_FORMAT_ARGB32, 160, 64);
    if (cairo_surface_status(surface) != CAIRO_STATUS_SUCCESS) return 3;
    cairo_t *ctx = cairo_create(surface);
    cairo_set_source_rgb(ctx, 0.95, 0.12, 0.20);
    cairo_paint(ctx);
    cairo_set_source_rgb(ctx, 1, 1, 1);
    cairo_move_to(ctx, 14, 18);
    PangoLayout *layout = pango_cairo_create_layout(ctx);
    pango_layout_set_text(layout, "Fio Quartz", -1);
    int width = 0, height = 0;
    pango_layout_get_pixel_size(layout, &width, &height);
    if (width <= 0 || height <= 0) return 4;
    pango_cairo_show_layout(ctx, layout);
    g_object_unref(layout);
    cairo_destroy(ctx);
    if (cairo_surface_write_to_png(surface, argv[1]) != CAIRO_STATUS_SUCCESS) return 5;
    cairo_surface_destroy(surface);
    GdkPixbuf *decoded = gdk_pixbuf_new_from_file(argv[1], NULL);
    if (!decoded || gdk_pixbuf_get_width(decoded) != 160 || gdk_pixbuf_get_height(decoded) != 64)
        return 6;
    const guchar *pixel = gdk_pixbuf_read_pixels(decoded);
    if (pixel[0] < 210 || pixel[1] > 55 || pixel[2] > 80) return 7;
    int white = 0;
    for (int y = 10; y < 48; y++) {
        for (int x = 10; x < 150; x++) {
            const guchar *p = pixel + y * gdk_pixbuf_get_rowstride(decoded) +
                             x * gdk_pixbuf_get_n_channels(decoded);
            if (p[0] > 200 && p[1] > 190 && p[2] > 190) white++;
        }
    }
    if (white < 8) return 8;
    printf("{\"native_coretext\":true,\"quartz_png_roundtrip\":true,\"text_width\":%d,"
           "\"text_height\":%d,\"text_pixels\":%d}\n", width, height, white);
    g_object_unref(decoded);
    return 0;
}
"""


GTK_SMOKE = r"""
#include <gtk/gtk.h>
#include <string.h>
#include <stdio.h>

int main(void) {
    if (!gtk_init_check(NULL, NULL)) return 1;
    GdkDisplay *display = gdk_display_get_default();
    if (!display || !strstr(G_OBJECT_TYPE_NAME(display), "Quartz")) return 2;
    GSettingsSchemaSource *global = g_settings_schema_source_get_default();
    if (!global) return 3;
    GSettingsSchema *file = g_settings_schema_source_lookup(global, "org.gtk.Settings.FileChooser", TRUE);
    GSettingsSchema *iface = g_settings_schema_source_lookup(global, "org.gnome.desktop.interface", TRUE);
    if (!file || !iface) return 4;
    g_settings_schema_unref(file);
    g_settings_schema_unref(iface);
    GtkWidget *window = gtk_window_new(GTK_WINDOW_TOPLEVEL);
    GtkWidget *action = gtk_button_new_with_label("Fio test control");
    gtk_container_add(GTK_CONTAINER(window), action);
    AtkObject *node = gtk_widget_get_accessible(action);
    const char *name = node ? atk_object_get_name(node) : NULL;
    if (!name || strcmp(name, "Fio test control") != 0) return 5;
    gtk_widget_destroy(window);
    puts("{\"native_gtk_quartz\":true,\"schema_cache_available\":true,"
         "\"toolkit_accessible_name\":true,\"native_voiceover_tested\":false}");
    return 0;
}
"""


def records(source_profile=PROFILE):
    meta = json.loads(source_profile.read_text(encoding="utf-8"), object_pairs_hook=unique)
    need(meta["architecture"] == "arm64" and meta["os_target"] == DEPLOYMENT,
         "Not the reviewed arm64 GUI source lock")
    choices = (*ORDER, PROXY["name"])
    selected = {}
    for row in [*meta["components"], PROXY, *EXTRA_PINS]:
        name = required_record(row)
        if name in choices:
            need(name not in selected, f"Duplicate source pin {name}")
            selected[name] = row
    need(set(selected) == set(choices)
         and len({row["archive"] for row in selected.values()}) == len(choices),
         "Missing GUI source pin or duplicate archive")
    return selected


def stages(entries, cache, names):
    report = {}
    for name in names:
        row = entries[name]
        with tarfile.open(hashed(cache, row)) as source:
            root, members = inspected_archive(source)
            files = {m.name for m in members if m.isfile()}
            need(all(f"{root}/{notice}" in files for notice in row["notice_candidates"]),
                 f"Missing pinned {name} upstream notice")
            if name in AUTO_OPTIONS:
                configure = text_file(source, f"{root}/configure", cap=2 << 20)
                for flag in AUTO_OPTIONS[name]:
                    inverse = (flag.replace("--disable-", "--enable-", 1)
                               if flag.startswith("--disable-") else flag.replace("--without-", "--with-", 1))
                    need(flag in configure or inverse in configure, f"{name} has no option {flag}")
                report[name] = {"root": root, "autoconf": list(AUTO_OPTIONS[name])}
                continue
            options = dict(row["meson_options"], **EXTRA_OPTIONS.get(name, {}))
            options.update(STAGE_OPTIONS.get(name, {}))
            configs = files & {f"{root}/meson.options", f"{root}/meson_options.txt"}
            if name != PROXY["name"]:
                need(len(configs) == 1, f"Missing pinned {name} Meson option declarations")
                meson_flags(text_file(source, configs.pop()), options)
            if name == "glib":
                wrapped = text_file(source, f"{root}/subprojects/proxy-libintl.wrap")
                need(f"source_filename = {PROXY['archive']}" in wrapped.splitlines()
                     and f"source_hash = {PROXY['sha256']}" in wrapped.splitlines(),
                     "GLib libintl wrap differs from the lock")
                need({f"{root}/subprojects/gvdb/meson.build",
                      f"{root}/subprojects/gvdb/LICENSES/LGPL-2.1-or-later.txt"} <= files,
                     "GLib no longer embeds licensed GVDB sources")
            report[name] = {"root": root, "meson": options}
    return report


def focus_patches(cache):
    parts = {}
    for name, row in GTK_FOCUS.items():
        patch = hashed(cache, row)
        need(patch.stat().st_size < (32 << 10), f"Unexpected size of {name}")
        payload = patch.read_text(encoding="utf-8")
        need(payload.startswith("From " + row["version"] + " "), f"Wrong upstream Git header for {name}")
        targets = [line for line in payload.splitlines() if line.startswith("diff --git ")]
        need(targets and all(re.fullmatch(r"diff --git a/(gdk|gtk)/[A-Za-z0-9_./-]+ b/(gdk|gtk)/[A-Za-z0-9_./-]+", t)
                             and ".." not in t for t in targets),
             f"Unexpected patch target in {name}")
        parts[name] = patch
    return parts


def apply_focus_patches(cache, gtk_source, *, git, env):
    for patch in focus_patches(cache).values():
        base = [git, "-C", str(gtk_source), "apply", "--whitespace=error"]
        subprocess.run([*base, "--check", str(patch)], env=env, check=True)
        subprocess.run([*base, str(patch)], env=env, check=True)


def checked_features(name, build):
    required = {
        "cairo": ("CAIRO_HAS_QUARTZ_SURFACE", "CAIRO_HAS_QUARTZ_FONT", "CAIRO_HAS_PNG_FUNCTIONS"),
        "pango": ("HAVE_CORE_TEXT",),
    }
    paths = {"cairo": build / "src/cairo-features.h", "pango": build / "config.h"}
    if name in required:
        conf = paths[name].read_text(encoding="utf-8")
        for ident in required[name]:
            need(re.search(rf"(?m)^#define\s+{ident}\s+1\s*$", conf),
                 f"{name} did not enable {ident}")


def compile_probe(c_source, name, work, programs, links, packages, env, *, argv=(), launch_env=None):
    c, exe = work / (name + ".c"), work / name
    c.write_text(c_source, encoding="utf-8")
    pc = shlex.split(query(programs["pkgconf"], "--cflags", "--libs", *packages, env=env))
    subprocess.run([programs["clang"], *links, str(c), *pc, "-o", str(exe)], env=env, check=True)
    return json.loads(query(str(exe), *argv, env=launch_env if launch_env is not None else env))


def native_gui(cache, work, xcode_build, jobs, through, entries, recipe):
    host = native_guard(xcode_build)
    xcrun = tool("xcrun", True)
    sdk = query(xcrun, "--sdk", "macosx", "--show-sdk-path")
    need(Path(sdk).is_absolute() and Path(sdk).is_dir(), "Wrong native SDK")
    programs = {name: tool(name) for name in ("meson", "ninja", "pkgconf", "python3")}
    programs.update({name: query(xcrun, "--find", name) for name in ("clang", "clang++")})
    folders = {name: work / name for name in ("prefix", "source", "build", "home", "tmp")}
    for directory in folders.values():
        directory.mkdir(mode=0o700)
    prefix = folders["prefix"]
    native, flags, links = native_files(work, prefix, sdk, programs, local_search=True)
    path = [str(prefix / "bin"), *(str(Path(v).parent) for v in programs.values()),
            "/usr/bin", "/bin", "/usr/sbin", "/sbin"]
    env = {
        "PATH": ":".join(dict.fromkeys(path)), "LANG": "C", "LC_ALL": "C",
        "HOME": str(folders["home"]), "TMPDIR": str(folders["tmp"]),
        "SDKROOT": sdk, "MACOSX_DEPLOYMENT_TARGET": DEPLOYMENT, "SOURCE_DATE_EPOCH": "0",
        "CC": programs["clang"], "CXX": programs["clang++"], "PKG_CONFIG": programs["pkgconf"],
        "PKG_CONFIG_PATH": "", "PKG_CONFIG_LIBDIR": f"{prefix}/lib/pkgconfig:{prefix}/share/pkgconfig",
    }
    auto_env = dict(env, CFLAGS=shlex.join(flags + ["-O2"]), LDFLAGS=shlex.join(links))
    owners, prior, configured = {}, {}, []
    selected = ORDER[: ORDER.index(through) + 1]
    for name in selected:
        print(f"==> Fio Quartz {len(configured) + 1}/{len(selected)}: {name}", flush=True)
        root = folders["source"] / name
        root.mkdir(mode=0o700)
        with tarfile.open(hashed(cache, entries[name])) as source:
            tree_name, members = inspected_archive(source)
            need(tree_name == recipe[name]["root"], f"{name}: changed archive root")
            source.extractall(root, members=members, filter="data")
        source_dir, build = root / tree_name, folders["build"] / name
        if name == "gtk+3":
            apply_focus_patches(cache, source_dir, git=tool("git", True),
                                env=dict(env, GIT_CONFIG_NOSYSTEM="1"))
        if name in AUTO_OPTIONS:
            build.mkdir(mode=0o700)
            cmd = [str(source_dir / "configure"), f"--prefix={prefix}", f"--libdir={prefix / 'lib'}",
                   "--enable-option-checking=fatal", "--enable-shared", "--disable-static",
                   *recipe[name]["autoconf"]]
            subprocess.run(cmd, cwd=build, env=auto_env, check=True)
            make = tool("make", True)
            subprocess.run([make, "-j", str(jobs)], cwd=build, env=auto_env, check=True)
            subprocess.run([make, "install"], cwd=build, env=auto_env, check=True)
        else:
            meson_opts = []
            if name == "glib":
                archive_path = source_dir / "subprojects/packagecache"
                archive_path.mkdir(mode=0o700)
                shutil.copyfile(hashed(cache, PROXY), archive_path / PROXY["archive"])
                meson_opts.append("--force-fallback-for=proxy-libintl")
            opts = [f"-D{k}={v}" for k, v in sorted(recipe[name]["meson"].items())]
            subprocess.run([programs["meson"], "setup", str(build), str(source_dir),
                            "--native-file", str(native), "--prefix", str(prefix), "--libdir", "lib",
                            "--buildtype=release", "--default-library=shared", "--wrap-mode=nodownload",
                            "--auto-features=disabled", *meson_opts, *opts], env=env, check=True)
            checked_features(name, build)
            effective = json.loads((build / "meson-info/intro-buildoptions.json").read_text(encoding="utf-8"))
            effective = {each["name"]: each["value"] for each in effective}
            for key, wanted in recipe[name]["meson"].items():
                got = effective[key]
                got = str(got).lower() if type(got) is bool else ",".join(got) if isinstance(got, list) else got
                need(got == wanted, f"{name}: unexpected configured {key}={got}")
            for target in (["-j", str(jobs)], ["install"]):
                subprocess.run([programs["ninja"], "-C", str(build), *target], env=env, check=True)
        present = dylib_names(prefix)
        need(all(present.get(k) == v for k, v in prior.items()), f"{name} modified an earlier dylib")
        diff = set(present) - set(prior)
        for base in LIBRARIES[name]:
            need(any(unit.startswith(base + ".") for unit in diff), f"{name} did not install {base}")
        owners.update({key: ("proxy-libintl" if key.startswith("libintl.") else name) for key in diff})
        prior = present
        configured.append(name)
    if "dbus" in selected:
        need(not (prefix / "bin/dbus-daemon").exists(), "D-Bus daemon enabled in a library-only diagnostic")
    schema_dir = prefix / "share/glib-2.0/schemas"
    if "gsettings-desktop-schemas" in selected:
        compiler = prefix / "bin/glib-compile-schemas"
        need(compiler.is_file() and schema_dir.is_dir(), "Missing native schema compiler or sources")
        subprocess.run([str(compiler), "--strict", str(schema_dir)], env=env, check=True)
        need((schema_dir / "gschemas.compiled").is_file(), "Schema compilation did not produce a cache")
    native_libs = describe_libs(prefix, owners, prior)
    visual, toolkit = None, None
    if "gdk-pixbuf" in selected:
        # Prove no additional image loader is needed for this diagnostic PNG path.
        no_loader_env = dict(env, GDK_PIXBUF_MODULE_FILE=str(work / "nonexistent-loaders.cache"))
        visual = compile_probe(
            SMOKE, "quartz-probe", work, programs, links,
            ("cairo-quartz", "pangocairo", "gdk-pixbuf-2.0"), env,
            argv=(str(work / "quartz-probe.png"),), launch_env=no_loader_env,
        )
        need(visual.get("quartz_png_roundtrip") is True and visual.get("native_coretext") is True
             and visual.get("text_width", 0) > 0 and visual.get("text_height", 0) > 0
             and visual.get("text_pixels", 0) >= 8, "Quartz probe did not verify text and PNG pixels")
    if "gtk+3" in selected:
        toolkit_env = dict(env, GSETTINGS_SCHEMA_DIR=str(schema_dir))
        toolkit = compile_probe(GTK_SMOKE, "gtk-quartz-probe", work, programs, links,
                                ("gtk+-3.0",), env, launch_env=toolkit_env)
        need(toolkit == {"native_gtk_quartz": True, "schema_cache_available": True,
                         "toolkit_accessible_name": True, "native_voiceover_tested": False},
             "GTK probe failed to see Quartz, schemas or toolkit-level accessible name")
    used = (*configured, PROXY["name"]) if "glib" in configured else tuple(configured)
    receipt = {
        "status": STATUS, "sdk_host": host, "through": through,
        "source_order": used, "sources": {name: entries[name]["sha256"] for name in used},
        "gtk_focus_patches": GTK_FOCUS if "gtk+3" in configured else {},
        "effective_recipe": {name: recipe[name] for name in used},
        "checked_native_dylibs": native_libs, "quartz_probe": visual, "gtk_probe": toolkit,
        "gtk_dylibs_built": "gtk+3" in configured,
        "clean_moved_bundle_not_tested": True,
        "voiceover_not_tested": True,
    }
    (work / "quartz-prerequisites-receipt.json").write_text(json.dumps(receipt, indent=2) + "\n",
                                                            encoding="utf-8")
    print(f"{STATUS}: {len(configured)} built projects, {len(native_libs)} dylibs")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(required=True, dest="mode")
    modes.add_parser("plan")
    for name in ("fetch", "verify", "build"):
        command = modes.add_parser(name)
        command.add_argument("--archives", type=Path, required=True)
        if name == "build":
            command.add_argument("--work", type=Path, required=True)
            command.add_argument("--xcode-build", required=True)
            command.add_argument("--through", choices=ORDER, default=DEFAULT_THROUGH)
            command.add_argument("--jobs", type=int, default=min(8, os.cpu_count() or 2))
    args = parser.parse_args()
    try:
        pins = records()
        full = (*ORDER, PROXY["name"])
        if args.mode == "plan":
            print(json.dumps({"status": "planning-only", "native_build_order": ORDER,
                              "default_end": DEFAULT_THROUGH, "additional_native_diagnostic": FULL_GTK,
                              "sources": [pins[n] for n in full], "gtk_focus_patches": GTK_FOCUS}, indent=2))
            return
        cache = safe_dir(args.archives)
        if args.mode == "fetch":
            fetch(cache, {**pins, **GTK_FOCUS}, order=(*full, *GTK_FOCUS), origins=URLS)
            return
        if args.mode == "verify":
            recipe = stages(pins, cache, full)
            patches = focus_patches(cache)
            print(json.dumps({"status": "offline-GUI-source-preflight-only", "source_count": len(recipe),
                              "verified_gtk_focus_patches": list(patches), "build_order": ORDER, "default_end": DEFAULT_THROUGH, "recipes": recipe}, indent=2))
            return
        need(1 <= args.jobs <= 32, "Use 1 to 32 build jobs")
        native_guard(args.xcode_build)
        subset = ORDER[: ORDER.index(args.through) + 1]
        if "glib" in subset:
            subset = (*subset, PROXY["name"])
        recipe = stages(pins, cache, subset)
        if "gtk+3" in subset:
            focus_patches(cache)  # Fail before expensive compile on a missing patch.
        native_gui(cache, safe_dir(args.work, fresh=True), args.xcode_build,
                   args.jobs, args.through, pins, recipe)
    except (OSError, ValueError, KeyError, TypeError, tarfile.TarError, subprocess.CalledProcessError) as exc:
        parser.exit(1, f"Fio Quartz source work blocked: {exc}\n")


if __name__ == "__main__":
    main()
