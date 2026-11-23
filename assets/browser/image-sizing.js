(() => {
    const out = [];
    for (const img of Array.from(document.images)) {
      if (!img.naturalWidth || !img.naturalHeight) continue;
      const box = img.getBoundingClientRect();
      if (box.width < 1 || box.height < 1) continue;
      const style = getComputedStyle(img);
      if (style.display === 'none' || style.visibility === 'hidden') continue;
      out.push({
        src: img.currentSrc || img.src,
        naturalWidth: img.naturalWidth,
        naturalHeight: img.naturalHeight,
        width: Math.round(box.width),
        height: Math.round(box.height),
      });
      if (out.length >= 500) break;
    }
    return out;
  })()
