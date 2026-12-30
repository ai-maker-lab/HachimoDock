import React, { useEffect, useRef, useState } from "react";

// Keep section headings clear of the sticky navigation with a little breathing room.
const navigationOffset = nav => nav.getBoundingClientRect().height + 12;

export default function SettingsSectionLinks({ links, label, active }) {
  const navigationRef = useRef(null);
  const clampedJump = useRef(null);
  const [activeSection, setActiveSection] = useState(links[0][0]);
  useEffect(() => {
    if (!active) return undefined;
    const nav = navigationRef.current;
    const sections = links.map(([key]) => document.getElementById(key));
    const update = () => {
      const root = document.scrollingElement;
      const atBottom = root.scrollTop > 0 && root.scrollTop + root.clientHeight >= root.scrollHeight - 1;
      if (atBottom) {
        setActiveSection(clampedJump.current ?? links.at(-1)[0]);
        return;
      }
      clampedJump.current = null;
      const cutoff = navigationOffset(nav) + 1; // Allow fractional scroll coordinates.
      let current = 0;
      for (let i = 1; i < sections.length; i++) {
        if (sections[i].getBoundingClientRect().top <= cutoff) current = i;
      }
      setActiveSection(links[current][0]);
    };
    const observer = new ResizeObserver(update);
    [nav, nav.parentElement, ...sections].forEach(element => observer.observe(element));
    window.addEventListener("scroll", update, { passive: true });
    window.addEventListener("resize", update);
    update();
    return () => {
      clampedJump.current = null;
      observer.disconnect();
      window.removeEventListener("scroll", update);
      window.removeEventListener("resize", update);
    };
  }, [active, links]);

  return (
      <nav ref={navigationRef} className="settings-section-links" aria-label={label}>
        {links.map(([key, label]) =>
          <button key={key} type="button" aria-current={activeSection === key ? "true" : undefined} onClick={() => {
            const section = document.getElementById(key);
            section.focus({ preventScroll: true });
            const distance = section.getBoundingClientRect().top - navigationOffset(navigationRef.current);
            window.scrollBy({ top: distance, behavior: "instant" });
            // A tall viewport can clamp several links to the same bottom position.
            const root = document.scrollingElement;
            clampedJump.current = root.scrollTop + root.clientHeight >= root.scrollHeight - 1 ? key : null;
            setActiveSection(key);
          }}>{label}</button>
        )}
      </nav>
  );
}
