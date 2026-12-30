import React, { useCallback, useEffect, useRef, useState } from 'react';

interface FloatingScrollProps {
  children: React.ReactNode;
  className?: string;
  resetKey?: string | number;
}

export const FloatingScroll: React.FC<FloatingScrollProps> = ({
  children,
  className = '',
  resetKey,
}) => {
  const wrapRef = useRef<HTMLDivElement>(null);
  const vpRef = useRef<HTMLDivElement>(null);
  const trackRef = useRef<HTMLDivElement>(null);
  const [hasOverflow, setHasOverflow] = useState(false);
  const [active, setActive] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [thumbH, setThumbH] = useState(36);
  const [thumbTop, setThumbTop] = useState(0);
  const hideTimer = useRef<number | null>(null);
  const dragRef = useRef<{ startY: number; startTop: number } | null>(null);

  const sync = useCallback((flash = false) => {
    const vp = vpRef.current;
    const track = trackRef.current;
    if (!vp || !track) return;
    const sh = vp.scrollHeight;
    const ch = vp.clientHeight;
    if (sh <= ch + 2) {
      setHasOverflow(false);
      setActive(false);
      return;
    }
    setHasOverflow(true);
    const th = track.clientHeight || ch - 12;
    const h = Math.max(36, (ch / sh) * th);
    const maxTop = Math.max(1, th - h);
    const ratio = vp.scrollTop / Math.max(1, sh - ch);
    setThumbH(h);
    setThumbTop(ratio * maxTop);

    if (flash) {
      setActive(true);
      if (hideTimer.current !== null) window.clearTimeout(hideTimer.current);
      if (!dragRef.current) {
        hideTimer.current = window.setTimeout(() => setActive(false), 900);
      }
    }
  }, []);

  useEffect(() => {
    const vp = vpRef.current;
    if (vp) vp.scrollTop = 0;
    const raf = requestAnimationFrame(() => sync(false));
    return () => cancelAnimationFrame(raf);
  }, [resetKey, sync]);

  useEffect(() => {
    const vp = vpRef.current;
    if (!vp) return;
    const ro = new ResizeObserver(() => sync(false));
    ro.observe(vp);
    if (vp.firstElementChild) ro.observe(vp.firstElementChild);
    sync(false);
    return () => ro.disconnect();
  }, [sync, children]);

  useEffect(() => {
    const onMove = (e: MouseEvent) => {
      if (!dragRef.current || !vpRef.current || !trackRef.current) return;
      const vp = vpRef.current;
      const trackH = trackRef.current.clientHeight;
      const maxScroll = Math.max(1, vp.scrollHeight - vp.clientHeight);
      const maxTravel = Math.max(1, trackH - thumbH);
      const dy = e.clientY - dragRef.current.startY;
      vp.scrollTop = dragRef.current.startTop + (dy / maxTravel) * maxScroll;
    };
    const onUp = () => {
      if (!dragRef.current) return;
      dragRef.current = null;
      setDragging(false);
      hideTimer.current = window.setTimeout(() => setActive(false), 800);
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
    return () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
    };
  }, [thumbH]);

  const onWrapMouseMove = (e: React.MouseEvent<HTMLDivElement>) => {
    const rect = wrapRef.current?.getBoundingClientRect();
    if (rect && rect.right - e.clientX < 24 && hasOverflow) {
      setActive(true);
      if (hideTimer.current !== null) window.clearTimeout(hideTimer.current);
    }
  };

  const onWrapMouseLeave = () => {
    if (!dragRef.current) {
      hideTimer.current = window.setTimeout(() => setActive(false), 500);
    }
  };

  return (
    <div
      ref={wrapRef}
      className={`floating-scroll-wrap ${className}`}
      onMouseMove={onWrapMouseMove}
      onMouseLeave={onWrapMouseLeave}
    >
      <div
        ref={vpRef}
        className="floating-scroll-viewport"
        onScroll={() => sync(true)}
      >
        {children}
      </div>
      <div
        ref={trackRef}
        className={`floating-sb-track${hasOverflow ? ' has-overflow' : ''}${active || dragging ? ' is-active' : ''}${dragging ? ' is-dragging' : ''}`}
        aria-hidden="true"
      >
        <div
          className="floating-sb-thumb"
          style={{ height: `${thumbH}px`, transform: `translateY(${thumbTop}px)` }}
          onMouseDown={(e) => {
            e.preventDefault();
            if (!vpRef.current) return;
            dragRef.current = { startY: e.clientY, startTop: vpRef.current.scrollTop };
            setDragging(true);
            setActive(true);
          }}
        />
      </div>
    </div>
  );
};
