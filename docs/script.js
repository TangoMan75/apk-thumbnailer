(() => {
  "use strict";

  // Mobile menu -----------------------------------------------------------
  const menu = document.querySelector(".mobile-menu");
  if (menu) {
    const summary = menu.querySelector("summary");
    const closeMenu = () => {
      if (!menu.open) return;
      menu.open = false;
    };

    menu.querySelectorAll("a").forEach((link) => {
      link.addEventListener("click", closeMenu);
    });

    document.addEventListener("click", (event) => {
      if (menu.open && !menu.contains(event.target)) closeMenu();
    });

    document.addEventListener("keydown", (event) => {
      if (event.key === "Escape" && menu.open) {
        closeMenu();
        summary.focus();
      }
    });
  }

  // Copy buttons ----------------------------------------------------------
  const status = document.getElementById("copy-status");
  const timers = new WeakMap();

  const legacyCopy = (text) => {
    const field = document.createElement("textarea");
    field.value = text;
    field.setAttribute("readonly", "");
    field.style.position = "fixed";
    field.style.left = "-9999px";
    field.style.top = "0";
    document.body.appendChild(field);
    field.select();
    let copied = false;
    try {
      copied = document.execCommand("copy");
    } catch {
      copied = false;
    }
    field.remove();
    return copied;
  };

  const copyText = async (text) => {
    if (navigator.clipboard && window.isSecureContext) {
      try {
        await navigator.clipboard.writeText(text);
        return true;
      } catch {
        // Fall through to the selection-based fallback.
      }
    }
    return legacyCopy(text);
  };

  document.querySelectorAll("[data-copy]").forEach((button) => {
    button.addEventListener("click", async () => {
      const text = button.dataset.copy || "";
      const label = button.dataset.label || button.textContent;
      button.dataset.label = label;

      const copied = await copyText(text);
      if (timers.has(button)) window.clearTimeout(timers.get(button));

      button.textContent = copied ? "Copied" : "Copy failed";
      button.classList.toggle("is-copied", copied);
      if (status) status.textContent = copied ? "Copied to clipboard." : "Copy failed.";

      timers.set(
        button,
        window.setTimeout(() => {
          button.textContent = label;
          button.classList.remove("is-copied");
          if (status) status.textContent = "";
        }, 1600),
      );
    });
  });

  // Lightbox --------------------------------------------------------------
  const dialog = document.getElementById("lightbox");
  if (dialog) {
    const image = dialog.querySelector("img");
    const imageButton = dialog.querySelector(".lightbox-image-button");
    const caption = dialog.querySelector("#lightbox-caption");
    const closeButton = dialog.querySelector(".lightbox-close");
    let lastFocus = null;

    const resetZoom = () => {
      imageButton.setAttribute("aria-pressed", "false");
      imageButton.setAttribute("aria-label", "Show full-size image");
    };

    const openLightbox = (trigger) => {
      const source = trigger.querySelector("img");
      lastFocus = trigger;
      image.src = trigger.getAttribute("href");
      image.alt = source ? source.alt : "";
      caption.textContent =
        trigger.dataset.caption || (source ? source.alt : "");
      resetZoom();
      dialog.hidden = false;
      document.body.classList.add("no-scroll");
      closeButton.focus();
    };

    const closeLightbox = () => {
      if (dialog.hidden) return;
      dialog.hidden = true;
      document.body.classList.remove("no-scroll");
      image.removeAttribute("src");
      image.alt = "";
      caption.textContent = "";
      resetZoom();
      if (lastFocus) {
        lastFocus.focus();
        lastFocus = null;
      }
    };

    imageButton.addEventListener("click", () => {
      const zoomed = imageButton.getAttribute("aria-pressed") === "true";
      imageButton.setAttribute("aria-pressed", String(!zoomed));
      imageButton.setAttribute(
        "aria-label",
        zoomed ? "Show full-size image" : "Show image fit to screen",
      );
    });

    document.querySelectorAll("[data-lightbox]").forEach((trigger) => {
      trigger.addEventListener("click", (event) => {
        if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) {
          return;
        }
        event.preventDefault();
        openLightbox(trigger);
      });
    });

    dialog.addEventListener("click", (event) => {
      if (event.target === dialog) closeLightbox();
    });

    closeButton.addEventListener("click", closeLightbox);

    document.addEventListener("keydown", (event) => {
      if (dialog.hidden) return;

      if (event.key === "Escape") {
        event.preventDefault();
        closeLightbox();
        return;
      }

      if (event.key !== "Tab") return;
      const focusable = Array.from(
        dialog.querySelectorAll(
          'button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])',
        ),
      ).filter((element) => !element.hasAttribute("disabled"));
      if (focusable.length === 0) return;

      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      if (event.shiftKey && document.activeElement === first) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
      }
    });
  }

  // Reveal on scroll ------------------------------------------------------
  const reveals = Array.from(document.querySelectorAll(".reveal"));
  const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  if (!("IntersectionObserver" in window) || reduceMotion) {
    reveals.forEach((element) => element.classList.add("is-visible"));
  } else {
    const observer = new IntersectionObserver(
      (entries) => {
        entries.forEach((entry) => {
          if (!entry.isIntersecting) return;
          entry.target.classList.add("is-visible");
          observer.unobserve(entry.target);
        });
      },
      { threshold: 0.12, rootMargin: "0px 0px -36px 0px" },
    );
    reveals.forEach((element) => observer.observe(element));
  }
})();
