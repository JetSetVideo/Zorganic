// Boot: load root state, then the graph, then start polling.
'use strict';
(async () => {
  try {
    await Z.refreshState();
    await Z.refreshGraph();
    await Z.poll();
    // A new window opens on the main page; a reload stays where it was.
    let v = 'home';
    try { v = sessionStorage.getItem('zorganic.view') || v; } catch (e) { /* storage disabled */ }
    // Deep link: #view=hub (used by the design swarm's screenshot script and bookmarks).
    const deep = /(?:^#|&)view=([a-z]+)/.exec(location.hash || '');
    if (deep) v = deep[1];
    if (!Z.views[v]) v = 'home';
    Z.clickDepth = 0;
    Z.go(v);
    setInterval(Z.poll, 1500);
    setInterval(() => Z.refreshGraph().catch(() => {}), 15000);
  } catch (e) {
    console.error(e);
    Z.status('could not reach the Zorganic core: ' + e.message, 'warn');
  }
})();
