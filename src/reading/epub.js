(initial) => {
    const root = document.scrollingElement || document.documentElement;
    const send = (kind, fields = {}) => window.webkit.messageHandlers.reader.postMessage({
        epoch: target.epoch, kind, ...fields
    });
    let target = initial;
    let blocks = [];
    const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)');
    const wheelDecayMs = 36;
    let wheelFrame = null;
    let wheelTarget = 0;
    let lastFrame = 0;
    let touchTarget = null;

    function stopWheel() {
        if (wheelFrame !== null) cancelAnimationFrame(wheelFrame);
        wheelFrame = null;
    }
    function advanceWheel(now) {
        const previous = scrollY;
        const remaining = wheelTarget - previous;
        const elapsed = Math.max(1, now - lastFrame);
        lastFrame = now;
        if (Math.abs(remaining) <= 2 || reducedMotion.matches) {
            scrollTo({top: wheelTarget, behavior: 'instant'});
            wheelFrame = null;
            return;
        }
        const step = remaining * (1 - Math.exp(-elapsed / wheelDecayMs));
        scrollBy({top: Math.sign(step) * Math.ceil(Math.abs(step)), behavior: 'instant'});
        wheelFrame = scrollY === previous ? null : requestAnimationFrame(advanceWheel);
    }
    window.readerWheel = delta => {
        touchTarget = null;
        const start = wheelFrame === null ? scrollY : wheelTarget;
        wheelTarget = Math.max(0, Math.min(root.scrollHeight - innerHeight, start + delta));
        if (wheelFrame === null) {
            lastFrame = performance.now();
            wheelFrame = requestAnimationFrame(advanceWheel);
        }
    };
    addEventListener('pointerdown', stopWheel, true);
    addEventListener('keydown', stopWheel, true);

    window.readerTouchpad = (delta, fling = false) => {
        stopWheel();
        if (fling && reducedMotion.matches) return;
        touchTarget = Math.max(0, Math.min(root.scrollHeight - innerHeight, (touchTarget ?? scrollY) + delta));
        scrollTo({top: touchTarget, behavior: fling ? 'smooth' : 'instant'});
        if (!fling) touchTarget = null;
    };
    addEventListener('scrollend', () => touchTarget = null);
    let restored = 0;
    if (document.body && !document.body.textContent.trim() &&
        !document.body.querySelector('img, svg, math, table, canvas, [style], [class]')) {
        const empty = document.createElementNS('http://www.w3.org/1999/xhtml', 'p');
        empty.textContent = '空白章节，本章没有正文，可前往下一章';
        document.body.append(empty);
    }

    let pageHeight;
    function layout() {
        pageHeight = root.scrollHeight;
        stopWheel();
        touchTarget = null;
        blocks = [{index: 0, top: 0}];
        for (const node of document.querySelectorAll('[data-reader-block]')) {
            if (!node.getClientRects().length) continue;
            const top = Math.round(node.getBoundingClientRect().top + scrollY);
            blocks.push({index: Number(node.getAttribute('data-reader-block')), top});
        }
        blocks.sort((a,b) => a.top - b.top);
        const i = Math.max(0, blocks.findIndex(b => b.index === target.block));
        const top = blocks[i].top;
        const next = blocks[i + 1]?.top ?? root.scrollHeight;
        scrollTo({top: top + target.fraction * (next - top), behavior: 'instant'});
        restored = scrollY;
    }
    window.readerJump = position => {
        target = position;
        getSelection().removeAllRanges();
        layout();
    };
    layout();
    new ResizeObserver(layout).observe(document.body || root);
    addEventListener('resize', layout);
    document.fonts.ready.then(layout);
    addEventListener('scroll', () => {
        if (pageHeight !== root.scrollHeight) return layout();
        if (scrollY === restored) return;
        restored = scrollY;
        let lo = 0, hi = blocks.length;
        while (lo + 1 < hi) {
            const mid = (lo + hi) >> 1;
            if (blocks[mid].top <= scrollY) lo = mid;
            else hi = mid;
        }
        const {index, top} = blocks[lo];
        const next = blocks[lo+1]?.top ?? root.scrollHeight;
        target.block = index;
        target.fraction = Math.min(1, Math.max(0, (scrollY - top) / Math.max(1, next - top)));
        send('position', {block:index, fraction:target.fraction});
    });

    function selection(event) {
        const sel = getSelection();
        if (!sel.rangeCount || sel.isCollapsed) return;
        const range = sel.getRangeAt(0);
        const text = sel.toString();
        const data = {text};
        if (text.length < 100) {
            const parent = range.startContainer.parentElement;
            const block = parent?.closest('p,li,blockquote,td,th,h1,h2,h3,h4,h5,h6,div,section,body');
            if (block && block.contains(range.endContainer)) {
                const before = document.createRange();
                before.selectNodeContents(block);
                before.setEnd(range.startContainer,range.startOffset);
                const after = document.createRange();
                after.selectNodeContents(block);
                after.setStart(range.endContainer,range.endOffset);
                data.before = before.toString().slice(-512);
                data.after = after.toString().slice(0,512);
            }
        }
        if (event) {
            data.x = event.clientX;
            data.y = event.clientY;
        }
        send('selection', data);
    }
    addEventListener('pointerdown', () => send('clear'), true);
    addEventListener('mouseup', e => { if (e.button === 0) selection(e); });
    addEventListener('keyup', e => { if (e.shiftKey || e.key === 'a') selection(); });
}
