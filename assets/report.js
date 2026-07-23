(() => {
  "use strict";

  const tabs = Array.from(document.querySelectorAll("[role='tab']"));
  const panels = Array.from(document.querySelectorAll("[role='tabpanel']"));
  const filter = document.querySelector("[data-table-filter]");

  function activateTab(tab) {
    const target = tab.getAttribute("aria-controls");
    tabs.forEach((item) => {
      const selected = item === tab;
      item.setAttribute("aria-selected", String(selected));
      item.tabIndex = selected ? 0 : -1;
    });
    panels.forEach((panel) => {
      panel.hidden = panel.id !== target;
    });
    if (filter) {
      filter.value = "";
      filterRows("");
    }
  }

  function activePanel() {
    return panels.find((panel) => !panel.hidden);
  }

  function filterRows(query) {
    const panel = activePanel();
    if (!panel) return;
    const normalized = query.trim().toLocaleLowerCase();
    panel.querySelectorAll("tbody tr[data-search]").forEach((row) => {
      row.hidden = normalized !== "" && !row.dataset.search.includes(normalized);
    });
  }

  tabs.forEach((tab, index) => {
    tab.addEventListener("click", () => activateTab(tab));
    tab.addEventListener("keydown", (event) => {
      if (!["ArrowLeft", "ArrowRight"].includes(event.key)) return;
      event.preventDefault();
      const direction = event.key === "ArrowRight" ? 1 : -1;
      const next = (index + direction + tabs.length) % tabs.length;
      tabs[next].focus();
      activateTab(tabs[next]);
    });
  });

  if (filter) {
    filter.addEventListener("input", () => filterRows(filter.value));
  }

  document.querySelectorAll(".sort-button").forEach((button) => {
    button.addEventListener("click", () => {
      const table = button.closest("table");
      const body = table && table.tBodies[0];
      if (!body) return;
      const column = Number(button.dataset.column);
      const numeric = button.dataset.numeric === "true";
      const ascending = button.dataset.direction !== "asc";
      const rows = Array.from(body.querySelectorAll("tr[data-search]"));
      rows.sort((left, right) => {
        const a = left.cells[column]?.dataset.value ?? left.cells[column]?.textContent ?? "";
        const b = right.cells[column]?.dataset.value ?? right.cells[column]?.textContent ?? "";
        const comparison = numeric
          ? Number(a) - Number(b)
          : a.localeCompare(b, undefined, { numeric: true, sensitivity: "base" });
        return ascending ? comparison : -comparison;
      });
      rows.forEach((row) => body.appendChild(row));
      table.querySelectorAll(".sort-button").forEach((item) => {
        item.removeAttribute("data-direction");
      });
      button.dataset.direction = ascending ? "asc" : "desc";
    });
  });
})();
