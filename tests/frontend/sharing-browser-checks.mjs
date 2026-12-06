import assert from 'node:assert/strict';
export async function runSharingChecks({ evaluate, wait, click, cdp, screenshot, base, sleep, fit }) {
    const panel = 'document.querySelector("[data-sharing-panel]")',
        ws = 'document.querySelector("[data-workspace-panel]")',
        form = 'document.querySelector("[data-grant-form]")';
    async function link(path) {
        await evaluate(
            'Array.from(document.querySelectorAll("aside a")).find(a=>a.getAttribute("href")===' +
                JSON.stringify(path) +
                ').click()',
        );
    }
    async function select(scope, index, value) {
        await evaluate(
            '(()=>{const e=' +
                scope +
                '.querySelectorAll("select")[' +
                index +
                '];e.value=' +
                JSON.stringify(value) +
                ';e.dispatchEvent(new Event("change",{bubbles:true}));})()',
        );
    }
    async function input(scope, selector, value) {
        await evaluate(
            '(()=>{const e=' +
                scope +
                '.querySelector(' +
                JSON.stringify(selector) +
                ');Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,"value").set.call(e,' +
                JSON.stringify(value) +
                ');e.dispatchEvent(new Event("input",{bubbles:true}));})()',
        );
    }
    await cdp('Emulation.clearDeviceMetricsOverride');
    await wait('innerWidth>1024');
    await click('English');
    await wait('document.documentElement.dir==="ltr"');
    await cdp('Page.navigate', { url: base + '/sharing' });
    await wait(panel + '?.innerText.includes("Shared by me")');
    await wait('document.querySelectorAll("[data-share-id]").length===3');
    assert.ok(
        await evaluate(panel + '.innerText.includes("Expired") && ' + panel + '.innerText.includes("Limit reached")'),
    );
    await screenshot('sharing-outgoing-desktop');
    await click('New share', panel);
    assert.equal(await evaluate(form + '.querySelectorAll("select")[1].value'), 'recipient');
    assert.equal(await evaluate(form + '.querySelector("option[value=\\\"3\\\"]").disabled'), true);
    await select(form, 0, '9007199254740993');
    await input(form, 'input[type=email]', 'unverified@other.test');
    await click('Create', form);
    await wait(form + '.querySelector("[role=alert]")!==null');
    assert.equal(await evaluate('document.querySelectorAll("[data-share-id]").length'), 3);
    await input(form, 'input[type=email]', 'new@example.test');
    await click('Access limits & password', form);
    await input(form, 'input[inputmode=numeric]', '0');
    await click('Create', form);
    await wait(form + '.querySelector("[role=alert]")!==null');
    await input(form, 'input[inputmode=numeric]', '4');
    await input(form, 'input[type=password]', 'sample-only-secret');
    await screenshot('sharing-create-desktop');
    await click('Create', form);
    await wait('!' + form + ' && document.querySelectorAll("[data-share-id]").length===4');
    assert.equal(await evaluate('document.body.innerText.includes("sample-only-secret")'), false);
    assert.ok(await evaluate(panel + '.innerText.includes("new@example.test")'));
    await click('Revoke', 'document.querySelector("[data-share-id=s1]")');
    await click('Cancel', panel);
    assert.ok(await evaluate('document.querySelector("[data-share-id=s1]").innerText.includes("Active")'));
    await click('Revoke', 'document.querySelector("[data-share-id=s1]")');
    await click('Confirm revoke', panel);
    await wait('document.querySelector("[data-share-id=s1]").innerText.includes("Revoked")');
    await link('/sharing?view=incoming');
    await wait(panel + '?.innerText.includes("Shared with me")');
    assert.equal(
        await evaluate(
            'Array.from(' +
                panel +
                '.querySelectorAll("button")).filter(b=>b.textContent.trim()==="Save to library").length',
        ),
        1,
    );
    await click('Save to library', panel);
    await click('Confirm copy', panel);
    await wait(
        panel +
            '.innerText.includes("Independent copy requested") && ' +
            panel +
            '.innerText.includes("Copy requested") && ' +
            panel +
            '.innerText.includes("Project brief.pdf")',
    );
    await link('/sharing?view=requests');
    await wait(panel + '?.innerText.includes("File requests")');
    await click('New request', panel);
    await wait(form + '?.innerText.includes("Upload only")');
    await input(form, 'input:not([type=search]):not([type=password]):not([type=datetime-local])', 'New collection');
    await select(form, 0, '10');
    await click('Access limits & password', form);
    await input(form, 'input[inputmode=numeric]', '5');
    await click('Create', form);
    await wait('!' + form + ' && document.querySelectorAll("[data-request-id]").length===2');
    await screenshot('sharing-requests-desktop');
    await link('/workspaces');
    await wait('document.querySelectorAll("[data-workspace-id]").length===3');
    await screenshot('shared-workspaces-desktop');
    await evaluate('document.querySelector("[data-workspace-id=team]").click()');
    await wait(ws + '?.innerText.includes("Design team")&&location.search.includes("id=team")');
    await click('Members', ws);
    await wait('document.querySelectorAll("[data-member-id]").length===3');
    assert.equal(await evaluate('document.querySelector(`[data-member-id="1"] select`)===null'), true);
    await click('Invite member', ws);
    await input(ws, 'input[type=email]', 'guest@example.test');
    await click('Send invitation', ws);
    await wait(
        ws +
            '.innerText.includes("guest@example.test") && document.querySelectorAll("[data-invitation-id]").length===2',
    );
    assert.equal(await evaluate('document.querySelectorAll("[data-member-id]").length'), 3);
    await screenshot('workspace-members-desktop');
    await select('document.querySelector(`[data-member-id="3"]`)', 0, 'editor');
    await click('Cancel', ws);
    assert.equal(await evaluate('document.querySelector(`[data-member-id="3"] select`).value'), 'viewer');
    await select('document.querySelector(`[data-member-id="3"]`)', 0, 'editor');
    await click('Confirm', ws);
    await wait('document.querySelector(`[data-member-id="3"] select`).value==="editor"');
    await click('Remove', 'document.querySelector(`[data-member-id="3"]`)');
    await click('Confirm', ws);
    await wait('document.querySelectorAll("[data-member-id]").length===2');
    await click('Revoke invitation', 'document.querySelector("[data-invitation-id=i-1]")');
    await click('Confirm', ws);
    await wait('document.querySelector("[data-invitation-id=i-1]").innerText.includes("Revoked")');
    await link('/workspaces');
    await wait('!!document.querySelector("[data-workspace-id=review]")');
    await evaluate('document.querySelector("[data-workspace-id=review]").click()');
    await wait(ws + '?.innerText.includes("Review group") && location.search.includes("review")');
    await click('Members', ws);
    await wait('document.querySelectorAll("[data-member-id]").length===3');
    assert.equal(
        await evaluate(
            'document.querySelector(`[data-member-id="1"] select`)===null && document.querySelector(`[data-member-id="2"] select`)===null',
        ),
        true,
    );
    assert.equal(await evaluate('document.querySelector(`[data-member-id="3"] option[value=manager]`)===null'), true);
    assert.equal(await evaluate('document.querySelector("[data-invitation-id=i-2] button")===null'), true);
    await click('Invite member', ws);
    assert.equal(await evaluate(ws + '.querySelector("section select option[value=manager]")===null'), true);
    await click('Cancel', ws);
    await link('/workspaces');
    await wait('!!document.querySelector("[data-workspace-id=read]")');
    await evaluate('document.querySelector("[data-workspace-id=read]").click()');
    await wait(locationSafe('read'));
    await click('Members', ws);
    await wait('document.querySelectorAll("[data-member-id]").length===3');
    assert.equal(await evaluate(ws + '.querySelectorAll("select").length'), 0);
    assert.equal(await evaluate(ws + '.innerText.includes("@example.test")'), false);
    assert.equal(await evaluate(ws + '.innerText.includes("Invite member")'), false);
    await cdp('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: false });
    await click('فارسی');
    await wait('document.documentElement.dir==="rtl" && innerWidth===390');
    await evaluate(
        '(()=>{const e=document.querySelector("header select[aria-label=ظاهر]");e.value="dark";e.dispatchEvent(new Event("change",{bubbles:true}));})()',
    );
    await wait('document.documentElement.classList.contains("dark")');
    await sleep(250);
    assert.equal(await evaluate(fit), true);
    assert.equal(
        await evaluate(
            'document.querySelector("[data-shell-content]").scrollWidth<=document.querySelector("[data-shell-content]").clientWidth',
        ),
        true,
    );
    await screenshot('workspace-dark-rtl-mobile');
    console.log(
        'PASS: Sharing design fixture, private default, encrypted exclusion, recipient failure, limits/password and no secret in records, revoke confirmation, incoming-copy eligibility, upload-only requests, role hierarchy, invitation/revoke, member changes, read-only view, RTL/dark containment.',
    );
    function locationSafe(id) {
        return (
            'location.search.includes(' +
            JSON.stringify('id=' + id) +
            ')&&' +
            ws +
            '?.querySelector("h1")?.textContent==="Reference library"'
        );
    }
}
