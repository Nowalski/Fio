"""Smoke test GitHub Pages under its real /Fio/ project path with Playwright."""
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import os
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
    context=browser.new_context(viewport={"width":width,"height":height},
                                reduced_motion="reduce" if reduced else "no-preference",
                                java_script_enabled=js)
    page=context.new_page()
    errors=[]
    responses=[]
    page.on("pageerror",lambda error:errors.append(str(error)))
    page.on("response",lambda response:responses.append((response.status,response.url)))
    assert page.goto(url,wait_until="networkidle").ok
    assert page.get_by_role("heading",name="Windows + Linux AI-powered Media Editor").is_visible()
    assert page.locator(".availability").first.inner_text().startswith("0.1.5 for Windows 11 x64")
    if js:
        assert page.evaluate("document.documentElement.scrollWidth === window.innerWidth"),width
        page.keyboard.press("Tab")
        assert page.locator(".skip").evaluate("e => document.activeElement===e")
        page.keyboard.press("Enter")
        assert page.locator("main").evaluate("e => document.activeElement===e")
        page.get_by_role("link",name="Explore Frame Lab").click()
        wipe=page.get_by_role("button",name="Wipe",exact=True)
        wipe.click()
        page.wait_for_function("document.querySelector('#gallery-image').src.endsWith('/assets/wipe.webp')")
        assert wipe.get_attribute("aria-pressed")=="true"
        wipe.press("ArrowRight")
        page.wait_for_function("document.querySelector('#gallery-image').src.endsWith('/assets/preview.webp')")
        preview=page.get_by_role("button",name="Timeline preview",exact=True)
        assert preview.get_attribute("aria-pressed")=="true"
        assert preview.evaluate("e => document.activeElement===e")
        page.get_by_text("What platforms are supported?",exact=True).click()
        assert page.get_by_text("The full player is built and tested on Windows 11 x64.",exact=False).is_visible()
        for a in page.locator('a[href^="#"]').all():
            dst=a.get_attribute("href")
            assert page.locator(dst).count()==1,dst
        for img in page.locator("main img").all():
            img.scroll_into_view_if_needed()
            handle=img.element_handle()
            page.wait_for_function("e => e.complete && e.naturalWidth > 0",arg=handle)
        assert not errors,errors
        assert not [x for x in responses if x[0]>=400],responses
        assert all(urlsplit(path).netloc==urlsplit(url).netloc for _,path in responses),responses
        page.goto(url,wait_until="networkidle")
        page.evaluate("window.scrollTo({top:0,behavior:'instant'})")
        if reduced:
            assert page.locator(".hero-content").evaluate("e => getComputedStyle(e).animationDuration")=="0s"
        else:
            page.wait_for_timeout(730)
        page.screenshot(path=str(OUT/f"fio-pages-{width}.png"))
        if width==1440:
            lab=page.locator("#frame-lab")
            lab.scroll_into_view_if_needed()
            lab.screenshot(path=str(OUT/"fio-pages-frame-lab.png"))
    else:
        assert not page.locator("[data-gallery-controls]").is_visible()
        assert page.get_by_role("link",name="Build from source").is_visible()
        assert page.get_by_role("link",name="Windows installer").is_visible()
    context.close()
    print(f"PASS /Fio/ viewport={width}×{height} reduced={reduced} js={js}",flush=True)

with ThreadingHTTPServer(("127.0.0.1",0),Handler) as server:
    thread=Thread(target=server.serve_forever,daemon=True)
    thread.start()
    base=f"http://127.0.0.1:{server.server_port}/Fio/"
    try:
        with sync_playwright() as p:
            browser=p.chromium.launch(headless=True,channel=os.getenv("FIO_SITE_BROWSER","chrome"),
              args=["--disable-background-networking","--disable-sync","--disable-gpu"])
            for width,height,reduced in ((1440,950,False),(390,844,True),(320,700,True)):
                verify(browser,base,width,height,reduced)
            verify(browser,base,390,820,True,js=False)
            browser.close()
    finally:
        server.shutdown()
