// Boot: load root state, then the graph, then start polling.
'use strict';
(async () => {
  try {
    await Z.refreshState();
    await Z.refreshGraph();
    await Z.poll();
    let v = 'control';
    try { v = localStorage.getItem('zorganic.view') || v; } catch (e) { /* storage disabled */ }
    // Deep link: #view=hub (used by the design swarm's screenshot script and bookmarks).
    const deep = /(?:^#|&)view=([a-z]+)/.exec(location.hash || '');
    if (deep) v = deep[1];
    if (!Z.views[v]) v = 'control';
    Z.clickDepth = 0;
    Z.go(v);
    setInterval(Z.poll, 1500);
    setInterval(() => Z.refreshGraph().catch(() => {}), 15000);
  } catch (e) {
    console.error(e);
    Z.status('could not reach the Zorganic core: ' + e.message, 'warn');
  }
})();
