(function () {
    "use strict";
    const format = new Intl.NumberFormat("pl-PL", {
        style: "percent", minimumFractionDigits: 2, maximumFractionDigits: 2, signDisplay: "exceptZero"
    });

    for (const panel of document.querySelectorAll("[data-seasonality]")) {
        const svg = panel.querySelector(".seasonality-chart");
        const series = Array.from(svg.querySelectorAll("[data-series]"), group => ({
            kind: group.dataset.series,
            label: group.dataset.label,
            points: Array.from(group.querySelectorAll("[data-return]"))
        }));
        const reference = series.reduce((longest, line) =>
            line.points.length > longest.length ? line.points : longest, []);
        const positions = reference.map(point => parseFloat(point.getAttribute("cx")) / 100);
        const cursor = svg.querySelector(".chart-cursor");
        const plotTop = Number(cursor.getAttribute("y1"));
        const plotBottom = Number(cursor.getAttribute("y2"));
        const tooltip = panel.querySelector(".season-tooltip");
        const heading = tooltip.querySelector("strong");
        const values = tooltip.querySelector(".season-tooltip-values");
        let active = -1;

        function select(index) {
            if (index === active) return;
            const rows = [];
            for (const line of series) {
                line.points[active]?.classList.remove("season-active");
                const point = line.points[index];
                if (!point) continue;
                point.classList.add("season-active");
                const row = document.createElement("div");
                row.className = "season-tooltip-row season-" + line.kind;
                const label = document.createElement("span");
                label.textContent = line.label;
                const value = document.createElement("span");
                value.textContent = format.format(Number(point.dataset.return));
                row.append(label, value);
                rows.push(row);
            }
            active = index;
            tooltip.hidden = index < 0;
            cursor.setAttribute("visibility", index < 0 ? "hidden" : "visible");
            if (index < 0) return;
            const x = reference[index].getAttribute("cx");
            cursor.setAttribute("x1", x);
            cursor.setAttribute("x2", x);
            heading.textContent = "Sesja " + (index + 1);
            values.replaceChildren(...rows);
        }

        function position(index, clientY) {
            const area = svg.getBoundingClientRect();
            const container = panel.getBoundingClientRect();
            const x = area.left + positions[index] * area.width - container.left;
            const y = clientY - container.top;
            const width = tooltip.offsetWidth;
            const height = tooltip.offsetHeight;
            const bottom = Math.min(container.bottom, window.innerHeight) - container.top;
            const left = x + width + 14 <= container.width ? x + 14 : x - width - 14;
            tooltip.style.left = Math.max(8, left) + "px";
            tooltip.style.top = Math.max(8, y + height + 14 <= bottom ? y + 14 : y - height - 14) + "px";
        }

        svg.addEventListener("pointermove", event => {
            const area = svg.getBoundingClientRect();
            const fraction = (event.clientX - area.left) / area.width;
            if (event.clientY < area.top + plotTop || event.clientY > area.top + plotBottom) {
                select(-1);
                return;
            }
            const index = positions.reduce((nearest, x, i) =>
                Math.abs(x - fraction) < Math.abs(positions[nearest] - fraction) ? i : nearest, 0);
            select(index);
            position(index, event.clientY);
        });
        svg.addEventListener("pointerleave", () => select(-1));
        svg.addEventListener("blur", () => select(-1));
        svg.addEventListener("keydown", event => {
            if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
            event.preventDefault();
            const next = active < 0 ? 0 : active + (event.key === "ArrowRight" ? 1 : -1);
            const index = Math.max(0, Math.min(reference.length - 1, next));
            select(index);
            position(index, reference[index].getBoundingClientRect().top);
        });
    }
})();
