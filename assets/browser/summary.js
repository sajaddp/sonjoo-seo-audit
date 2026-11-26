(() => {
  const samples = globalThis.seoAuditReadings?.();
  if (!samples) return {};
  const { readings, delays, interactions } = samples;
  const summary = {};
  for (const key of ['FCP', 'LCP', 'TTFB', 'INP']) {
    if (readings[key]) summary[key.toLowerCase()] = Math.round(readings[key].value);
  }
  if (readings.CLS) {
    summary.cls = Number(readings.CLS.value.toFixed(3));
  }
  const attribution = readings.LCP?.attribution;
  const lcp = attribution?.element;
  if (lcp) summary.lcpElement = lcp;
  const entry = attribution?.lcpEntry ?? readings.LCP?.entries?.at(-1);
  if (entry) {
    const element = entry.element;
    const tag = element?.localName;
    const image = tag === 'img' || tag === 'image';
    const url = entry.url || (image ? element.currentSrc : '') || '';
    const networkUrl = /^https?:\/\//i.test(url);
    const type = image ? 'image'
      : tag === 'video' ? (networkUrl && element.poster === url ? 'video-poster' : 'video-frame')
      : url ? 'background-image' : element ? 'text' : 'unknown';
    const resource = attribution?.lcpResourceEntry;
    const preload = networkUrl && Array.from(document.querySelectorAll('link[as="image" i][rel~="preload" i]')).some(link =>
      (!link.media || matchMedia(link.media).matches)
        && (link.imageSrcset ? resource?.initiatorType === 'link' && resource.name === url : link.href === url)
    );
    summary.lcpCandidate = {
      type, element: lcp || tag || null, src: networkUrl ? url.slice(0, 2048) : null,
      hasPreload: preload, hasFetchPriority: element?.getAttribute('fetchpriority')?.toLowerCase() === 'high',
      isLazyLoaded: image && element?.getAttribute('loading')?.toLowerCase() === 'lazy',
    };
  }
  const shifted = readings.CLS?.attribution?.largestShiftTarget;
  if (shifted) summary.clsLargestShiftTarget = shifted;
  if (readings.FCP) {
    let blocked = 0;
    for (const [start, duration] of delays) {
      if (start + duration > readings.FCP.value) blocked += Math.max(0, duration - 50);
    }
    summary.tbt = Math.round(blocked);
  }
  if (summary.inp === undefined && interactions.size) {
    const ranked = Array.from(interactions.values()).sort((a, b) => b - a);
    const rank = Math.floor((performance.interactionCount || ranked.length) / 50);
    summary.inp = Math.round(ranked[Math.min(rank, ranked.length - 1)]);
    summary.inpSource = 'event-timing-fallback';
  }
  return summary;
})()
