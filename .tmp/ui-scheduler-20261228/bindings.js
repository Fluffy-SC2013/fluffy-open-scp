/* The game keeps its own economic calculations, samples and time base. */
var ScpBindings = (function () {
    "use strict";
    function height(node, value) { node.SetHeight(value); }
    function current(node) { return node.mHeight; }
    function demand() {
        var island = new ScpSchedule.Island(), mounted = false;
        function present(rows) {
            var i, row, parentHeight, offset;
            if (island.dead) return;
            if (mounted && rows.length * 2 !== island.cells.length) {
                island.dispose(); island = new ScpSchedule.Island(); mounted = false;
            }
            if (!mounted) {
                for (i = 0; i < rows.length; ++i) {
                    island.bind(rows[i][1],height,current);
                    island.bind(rows[i][3],height,current);
                }
                mounted = true;
            }
            for (i = 0; i < rows.length; ++i) {
                row = rows[i]; offset = 2*i;
                parentHeight = row[1].mParentControl.mHeight;
                if (island.cells[offset].node !== row[1] || island.cells[offset+1].node !== row[3]) {
                    island.dispose();
                    island = new ScpSchedule.Island();
                    mounted = false;
                    return present(rows);
                }
                island.set(offset,Math.min(Math.max(row[0]/row[4]-0.05,0),1)*parentHeight);
                island.set(offset+1,Math.min(Math.max(row[2]/row[4]-0.05,0),1)*parentHeight);
            }
            island.flush();
        }
        return {present:present, dispose:function(){island.dispose();}, invalidate:function(){island.invalidate();}};
    }
    return {demand:demand};
}());
