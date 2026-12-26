;(() => {
  const readings = Object.create(null);
  const delays = [];
  const interactions = new Map();
  // Keep only the timestamp. A quiet network can still have pending DOM updates.
  let changed = performance.now();
  const observer = new MutationObserver(() => { changed = performance.now(); });
  addEventListener('load', () => {
    changed = performance.now();
    observer.observe(document, { subtree: true, childList: true, attributes: true, characterData: true });
  }, { once: true });
  const readiness = () => {
    if (document.readyState !== 'complete' || performance.now() - changed < 150) return 'changing';
    if (!readings.FCP || !readings.LCP || document.fonts.status !== 'loaded' ||
        document.querySelector('script:not([type="application/ld+json" i]),iframe,frame,video,audio,object,embed,meta[http-equiv="refresh" i],[onload],[onerror]') ||
        document.getAnimations().length) return 'dynamic';
    return 'static';
  };
  Object.defineProperty(globalThis, 'seoAuditReadings', {
    value: () => ({ readings, delays, interactions, readiness }),
  });

  for (const metric of ['CLS', 'FCP', 'INP', 'LCP', 'TTFB']) {
    const observe = webVitals[`on${metric}`];
    if (typeof observe === 'function') {
      observe((sample) => { readings[metric] = sample; }, { reportAllChanges: true });
    }
  }

  const listen = (type, onEntry, options = {}) => {
    if (!PerformanceObserver.supportedEntryTypes.includes(type)) return;
    new PerformanceObserver((batch) => batch.getEntries().forEach(onEntry))
      .observe({ type, buffered: true, ...options });
  };
  listen('longtask', ({ duration, startTime }) => delays.push([startTime, duration]));
  listen('event', ({ interactionId, duration }) => {
    if (interactionId) {
      interactions.set(interactionId, Math.max(interactions.get(interactionId) ?? 0, duration));
    }
  }, { durationThreshold: 16 });
})();
