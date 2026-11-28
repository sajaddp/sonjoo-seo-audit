(() => {
  const measured = [];
  for (const image of document.images) {
    if (!image.complete || image.naturalWidth < 1 || image.naturalHeight < 1) continue;
    const bounds = image.getBoundingClientRect();
    if (bounds.width < 1 || bounds.height < 1 || getComputedStyle(image).visibility !== 'visible') continue;
    measured.push({
      src: image.currentSrc,
      naturalWidth: image.naturalWidth,
      naturalHeight: image.naturalHeight,
      width: Math.round(bounds.width),
      height: Math.round(bounds.height),
    });
    if (measured.length === 500) break;
  }
  return measured;
})()
