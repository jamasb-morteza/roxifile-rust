import { chooseTheme } from './ux-audit-browser.mjs';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';

export async function runGalleryChecks({
    evaluate,
    wait,
    click,
    cdp,
    screenshot,
    search,
    fit,
    audio,
    player,
    temp,
    galleryMedia,
    sleep,
    base,
}) {
    const library = 'document.querySelector("[data-gallery-library]")';
    const viewer = 'document.querySelector("[data-gallery-viewer]")';
    const assetCount = 'document.querySelectorAll("[data-gallery-asset]").length';
    async function setSelect(label, value, scope = library) {
        await evaluate(
            '(()=>{const e=Array.from(' +
                scope +
                '.querySelectorAll("select")).find(s=>s.getAttribute("aria-label")===' +
                JSON.stringify(label) +
                ');e.value=' +
                JSON.stringify(value) +
                ';e.dispatchEvent(new Event("change",{bubbles:true}));})()',
        );
    }
    async function visitLink(path) {
        await evaluate(
            'Array.from(document.querySelectorAll("aside a")).find(a=>a.getAttribute("href")===' +
                JSON.stringify(path) +
                ').click()',
        );
    }
    async function key(name) {
        const code = { Escape: 27, ArrowLeft: 37, ArrowRight: 39 }[name];
        await cdp('Input.dispatchKeyEvent', {
            type: 'rawKeyDown',
            key: name,
            code: name,
            windowsVirtualKeyCode: code,
            nativeVirtualKeyCode: code,
        });
        await cdp('Input.dispatchKeyEvent', {
            type: 'keyUp',
            key: name,
            code: name,
            windowsVirtualKeyCode: code,
            nativeVirtualKeyCode: code,
        });
    }
    await cdp('Emulation.clearDeviceMetricsOverride');
    await wait('innerWidth>1024');
    await click('English');
    await wait('document.documentElement.dir==="ltr"');
    await chooseTheme({ evaluate, wait }, 'light');
    await click('Close panel', player);
    await evaluate('document.querySelector("[data-transfer-slot] aside > button").click()');
    await evaluate('document.querySelector("header [data-workspace-id=\\"gallery\\"]")?.click()');
    await wait('location.pathname==="/gallery" && ' + assetCount + '===24');
    assert.equal(await evaluate(audio + '===window.__musicAudio && !' + audio + '.paused'), true);
    assert.equal(await evaluate('document.querySelector("[data-transfer-slot] aside")===window.__transfer'), true);
    await wait('document.querySelector("[data-gallery-asset] img")?.naturalWidth===320');
    await wait(
        'Array.from(document.querySelectorAll("[data-gallery-day]")).map(s=>s.dataset.galleryDay).join(",")==="2026-12-05,2026-12-03,2026-11-18"',
    );
    assert.ok(await evaluate(library + '.innerText.includes("Includes added dates")'));
    await screenshot('gallery-timeline-desktop');
    await click('Load more', library);
    await wait(assetCount + '===32');
    await wait('document.querySelector("[data-gallery-day=unknown]")!==null');
    await search('Mountain light');
    await wait(assetCount + '===1');
    await search('no matching asset');
    await wait(library + '.innerText.includes("No matching media")');
    await search('');
    await setSelect('Media type', 'video');
    await wait(assetCount + '===1');
    await setSelect('Media type', 'all');
    await setSelect('Month', '2026-12');
    await wait(assetCount + '===8');
    await setSelect('Month', 'unknown');
    await wait(assetCount + '===2');
    await wait(
        'Array.from(document.querySelectorAll("[data-gallery-asset]")).every(a=>a.innerText.includes("No thumbnail"))',
    );
    await click('Open: Broken preview.png', library);
    await wait(viewer + '?.innerText.includes("Media cannot be displayed")');
    await click('Retry', viewer);
    await wait(viewer + '?.innerText.includes("Media cannot be displayed")');
    await click('Close viewer', viewer);
    await wait('!' + viewer);
    await wait('document.activeElement?.getAttribute("aria-label")==="Open: Broken preview.png"');
    await setSelect('Month', '');
    await click('Open: Mountain light.png', library);
    await wait(viewer + '?.open && ' + viewer + '.querySelector("img")?.naturalWidth===640');
    assert.equal(await evaluate(viewer + '.querySelector("aside")===null'), true);
    assert.equal(await evaluate(viewer + '.getBoundingClientRect().width'), await evaluate('innerWidth'));
    await click('Zoom in', viewer);
    await wait(viewer + '.querySelector("[data-gallery-zoom]")?.dataset.galleryZoom==="1.25"');
    await click('Reset zoom', viewer);
    await wait(viewer + '.querySelector("[data-gallery-zoom]")?.dataset.galleryZoom==="1"');
    await click('Metadata', viewer);
    await wait(viewer + '.innerText.includes("Capture date")&&' + viewer + '.innerText.includes("640 × 480")');
    assert.ok(
        await evaluate(
            'Array.from(' +
                viewer +
                '.querySelectorAll("bdi")).some(el=>el.title===' +
                JSON.stringify(galleryMedia.sizes['1'] + ' B') +
                ')',
        ),
    );
    await screenshot('gallery-viewer-desktop');
    // Download the actual original and verify exact saved bytes.
    await cdp('Page.setDownloadBehavior', { behavior: 'allow', downloadPath: temp });
    await evaluate(viewer + '.querySelector("a[download]").click()');
    let downloaded;
    for (let i = 0; i < 60; i++) {
        try {
            downloaded = await readFile(join(temp, 'Mountain light.png'));
            break;
        } catch {
            await sleep(100);
        }
    }
    assert.deepEqual(downloaded, galleryMedia.originals.get('1'));
    await click('Next asset', viewer);
    await wait(viewer + '.querySelector("h2")?.textContent==="Coastal morning.png"');
    await key('ArrowRight');
    await wait(viewer + '.querySelector("video")?.readyState>=1');
    assert.equal(await evaluate(viewer + '.querySelector("video").paused'), true);
    // Real video user gesture, never autoplay.
    const play = await cdp('Runtime.evaluate', {
        expression: viewer + '.querySelector("video").play()',
        userGesture: true,
        awaitPromise: true,
        returnByValue: true,
    });
    assert.equal(play.exceptionDetails, undefined);
    await wait(viewer + '.querySelector("video").currentTime>0');
    await evaluate('window.__galleryVideo=' + viewer + '.querySelector("video");true;');
    await screenshot('gallery-video-desktop');
    await click('Previous asset', viewer);
    await wait(viewer + '.querySelector("img")?.naturalWidth===640');
    assert.equal(await evaluate('window.__galleryVideo.paused && !window.__galleryVideo.getAttribute("src")'), true);
    await key('Escape');
    await wait('!' + viewer);
    await wait('document.activeElement?.getAttribute("aria-label")==="Open: Mountain light.png"');
    // Select and add to album (membership only).
    await click('Select', library);
    await click('Select: Mountain light.png', library);
    await click('Select: Coastal morning.png', library);
    await wait(library + '.innerText.includes("2 selected")');
    await setSelect('Destination album', 'empty');
    await click('Add to album', library);
    await visitLink('/gallery?view=albums');
    await wait('document.querySelectorAll("[data-gallery-album]").length===3');
    await screenshot('gallery-albums-desktop');
    await evaluate('document.querySelector("[data-gallery-album=empty]").click()');
    await wait('location.search.includes("album=empty") && ' + assetCount + '===2');
    await click('Select', library);
    await click('Select: Mountain light.png', library);
    await click('Remove from album', library);
    await wait(assetCount + '===1');
    await visitLink('/gallery');
    await wait(assetCount + '===24');
    assert.ok(
        await evaluate(
            'Array.from(document.querySelectorAll("[data-gallery-asset]")).some(el=>el.dataset.galleryAsset==="1")',
        ),
    );
    await click('Favorite: Coastal morning.png', library);
    await visitLink('/gallery?view=favorites');
    await wait(assetCount + '===3');
    await click('Favorite: Coastal morning.png', library);
    await wait(assetCount + '===2');
    await visitLink('/gallery?view=videos');
    await wait(assetCount + '===1');
    await visitLink('/gallery');
    await wait(assetCount + '===24');
    // Mobile layout: player and transfers remain below scrollable content.
    await cdp('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: false });
    await click('فارسی');
    await wait('document.documentElement.dir==="rtl" && innerWidth===390');
    await chooseTheme({ evaluate, wait }, 'dark');
    await wait('document.documentElement.classList.contains("dark")');
    await sleep(250);
    assert.equal(await evaluate(fit), true);
    assert.equal(
        await evaluate(
            'document.querySelector("[data-shell-content]").scrollWidth<=document.querySelector("[data-shell-content]").clientWidth',
        ),
        true,
    );
    await screenshot('gallery-dark-rtl-mobile');
    await click('باز کردن: Mountain light.png', library);
    await wait(viewer + '?.querySelector("img")?.naturalWidth===640');
    await click('مشخصات رسانه', viewer);
    await wait(viewer + '.innerText.includes("تاریخ ثبت تصویر")');
    assert.equal(await evaluate(viewer + '.scrollWidth<=' + viewer + '.clientWidth'), true);
    assert.equal(await evaluate(viewer + '.querySelector("header bdi").dir'), 'ltr');
    assert.equal(await evaluate(viewer + '.querySelector("header bdi").textContent'), '1 / 32');
    await screenshot('gallery-viewer-dark-rtl-mobile');
    await key('ArrowLeft');
    await wait(viewer + '.querySelector("h2")?.textContent==="Coastal morning.png"');
    await evaluate('window.dispatchEvent(new Event("roxifile:offline-owner-change"))');
    await wait('!' + viewer + ' && ' + audio + '.paused');
    // Full navigation is intentional here; persistence across reload is not claimed.
    await cdp('Page.navigate', { url: base + '/gallery?status=loading' });
    await wait('document.querySelector("[data-gallery-library]")?.innerText.includes("در حال بارگذاری گالری")');
    assert.equal(await evaluate(assetCount), 0);
    await cdp('Page.navigate', { url: base + '/gallery?status=error' });
    await wait('document.querySelector("[data-gallery-library]")?.innerText.includes("گالری در دسترس نیست")');
    assert.equal(await evaluate(assetCount), 0);
    await click('تلاش مجدد', library);
    await wait(assetCount + '===24');
    console.log(
        'PASS: Gallery timeline, real PNG, corrupt and missing thumbnail, search/type/date/empty, paginated loading, photo viewer, keyboard and focus, zoom, exact metadata and download bytes, real MP4 playback and release, album membership, favorites, shared persistent music/transfer, dark mobile RTL and scope cleanup.',
    );
}
