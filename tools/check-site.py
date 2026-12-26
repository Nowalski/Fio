"""Smoke test GitHub Pages under its real /Fio/ project path with Playwright."""
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import os
import re
from threading import Thread
from urllib.parse import urlsplit

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "artifacts/site-launch"
OUT.mkdir(parents=True, exist_ok=True)

class Handler(SimpleHTTPRequestHandler):
    def __init__(self,*args,**kwargs):
        super().__init__(*args,directory=str(ROOT/"site"),**kwargs)
    def translate_path(self,path):
        if urlsplit(path).path.startswith("/Fio/"):
            return super().translate_path(path[4:])
        return super().translate_path("/__outside_pages_site__")
    def log_message(self,*args):
        pass

def verify(browser, url, width, height, reduced, js=True):
    context=browser.new_context(viewport={"width":width,"height":height},has_touch=width<=900,
                                reduced_motion="reduce" if reduced else "no-preference",
                                java_script_enabled=js)
    page=context.new_page()
    errors=[]
    responses=[]
    page.on("pageerror",lambda error:errors.append(str(error)))
    page.on("response",lambda response:responses.append((response.status,response.url)))
    assert page.goto(url,wait_until="networkidle").ok
    html=page.content()
    assert page.locator("h1#hero-title").inner_text()=="Fio"
    assert page.locator(".hero-window").bounding_box()["width"]>width*.45
    # The download section names the version its links point to.
    linked=set(re.findall(r"releases/download/v([0-9.]+)/",html))
    assert len(linked)==1,linked
    version=linked.pop()
    assert page.get_by_text(f"Version {version}",exact=True).count()==1,version
    assert page.get_by_role("link",name="Windows installer").is_visible()
    assert page.get_by_role("link",name="Download .deb").count()==1
    preview=page.locator("#mac-preview")
    assert preview.is_visible() and "Apple Silicon" in preview.inner_text()
    assert "macOS 15" in preview.inner_text() and "notarized" in preview.inner_text()
    assert preview.get_by_role("link",name="Mac ZIP on GitHub").get_attribute("href")=="https://github.com/Nowalski/Fio/releases/latest"
    for a in page.locator('a[href^="#"]').all():
        dst=a.get_attribute("href")
        if dst!="#":
            assert page.locator(dst).count()==1,dst
    assert page.evaluate("document.documentElement.scrollWidth <= window.innerWidth"),width
    wipe=page.locator("[data-wipe]")
    slider=wipe.locator('input[type="range"]')
    center=page.locator("[data-center]")
    crop=page.locator("[data-compare] .toggle")
    if js:
        page.keyboard.press("Tab")
        assert page.locator(".skip").evaluate("e => document.activeElement===e")
        page.keyboard.press("Enter")
        assert page.locator("main#content").evaluate("e => document.activeElement===e")
        for img in page.locator("main img").all():
            if not img.is_visible():
                continue  # hidden at this width
            # Avoid racing the skip link's smooth scroll while loading lazy images.
            img.evaluate("e => e.scrollIntoView({block:'center',inline:'center',behavior:'instant'})")
            img.evaluate("e => e.decode()")
            assert img.evaluate("e => e.naturalWidth > 0"),img.get_attribute("src")
        assert not errors,errors
        assert not [x for x in responses if x[0]>=400],responses
        assert all(urlsplit(path).netloc==urlsplit(url).netloc for _,path in responses),responses
        page.evaluate("window.scrollTo({top:0,behavior:'instant'})")
        page.wait_for_timeout(300 if reduced else 730)
        page.screenshot(path=str(OUT/f"fio-pages-{width}.png"))
        if width>=1024:
            hero=page.locator(".hero-window").bounding_box()
            assert hero["y"]+hero["height"]<=height,hero
        wipe.scroll_into_view_if_needed()
        slider.focus()
        page.keyboard.press("Home")
        assert slider.input_value()=="0" and not wipe.locator(".wipe-a").is_visible()
        page.keyboard.press("End")
        assert slider.input_value()=="100" and not wipe.locator(".wipe-b").is_visible()
        page.keyboard.press("ArrowLeft")
        assert slider.get_attribute("aria-valuetext")=="99% Amber, 1% Lunar"
        box=wipe.bounding_box()
        x,y=box["x"]+.25*box["width"],box["y"]+.5*box["height"]
        page.mouse.move(x,y)
        assert slider.input_value()=="99", "Hover must preserve keyboard changes"
        if width<=900:
            page.touchscreen.tap(x,y)
        else:
            page.mouse.down()
            page.mouse.move(x+.5*box["width"],y)
            page.mouse.up()
        assert slider.input_value()==("25" if width<=900 else "75")
        center.click()
        assert slider.input_value()=="50"
        assert wipe.locator(".wipe-a").is_visible() and wipe.locator(".wipe-b").is_visible()
        crop.get_by_role("button",name="Before").click()
        assert page.locator("[data-compare]").get_attribute("data-show")=="before"
        crop.get_by_role("button",name="After").click()
        assert crop.get_by_role("button",name="After").get_attribute("aria-pressed")=="true"
        assert not errors,errors
        page.locator("#download .get").scroll_into_view_if_needed()
        preview.screenshot(path=str(OUT/f"fio-mac-preview-{width}.png"))
    else:
        assert not center.is_visible() and not slider.is_visible() and not crop.is_visible()
        assert "Drag the divider" not in page.locator("#wipe-help").inner_text()
    context.close()
    print(f"PASS /Fio/ viewport={width}×{height} reduced={reduced} js={js}",flush=True)

with ThreadingHTTPServer(("127.0.0.1",0),Handler) as server:
    thread=Thread(target=server.serve_forever,daemon=True)
    thread.start()
    base=f"http://127.0.0.1:{server.server_port}/Fio/"
    try:
        with sync_playwright() as p:
            # FIO_SITE_BROWSER: a Chrome channel ("chrome" by default), an
            # executable path, or empty for Playwright's own Chromium.
            choice=os.getenv("FIO_SITE_BROWSER","chrome")
            where=({"executable_path":choice} if os.path.sep in choice
                   else {"channel":choice} if choice else {})
            browser=p.chromium.launch(headless=True,**where,
              args=["--disable-background-networking","--disable-sync","--disable-gpu"])
            for width,height,reduced in ((1440,950,False),(1024,768,True),(768,1024,True),(390,844,True),(320,700,True)):
                verify(browser,base,width,height,reduced)
            verify(browser,base,390,820,True,js=False)
            browser.close()
    finally:
        server.shutdown()
