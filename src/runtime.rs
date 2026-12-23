// runtime — part of the laghu compiler (module map in main.rs).
use crate::*;
use std::fmt::Write as _;

// ---------- collections runtime (0.6.0): persistent vectors ----------
// List<String> / List<Int> / List<Record> state fields are persistent
// vectors: a 32-way trie of refcounted nodes holding refcounted items.
// Snapshot = retain the root (O(1), no copy). Mutation copies only the
// path to the changed leaf (copy-on-write); every other node is shared
// by pointer identity, which is also the diff fast path. Strings are
// copy-on-write objects with inline small-string storage (<=31 bytes
// never heap-allocate beyond the object itself). No GC: deterministic
// refcounting, live-node/item counters for leak checks.

pub(crate) fn pv_type(elem: &str) -> String {
    match elem {
        "String" => "LaghuPVStr".into(),
        "Int" => "LaghuPVInt".into(),
        other => format!("LaghuPV{}", other),
    }
}
pub(crate) fn pv_fn(elem: &str) -> String { pv_type(elem) } // macro: PREFIX_suffix
pub(crate) fn rec_fn(name: &str) -> String { format!("laghu_rec_{}", name.to_lowercase()) }
/// Generic instantiation suffix for a payload type name (0.27.0:
/// records join scalars/String). Clone/dict/box names derive from it.
pub(crate) fn generic_suffix(type_name: &str) -> String {
    match type_name {
        "String" => "str".into(),
        "Int" | "Int32" | "UInt32" | "Byte" | "Char" => "int".into(),
        "Bool" => "bool".into(),
        "F32" | "F64" => "float".into(),
        other => format!("rec_{}", other.to_lowercase()),
    }
}
pub(crate) fn suffix_type_name(gen: &Gen, suffix: &str) -> String {
    match suffix {
        "str" => "String".into(),
        "bool" => "Bool".into(),
        "float" => "F64".into(),
        "int" => "Int".into(),
        other => gen.records.iter().map(|(n, _, _)| n.clone())
            .find(|n| generic_suffix(n) == other)
            .unwrap_or_else(|| "Int".into()),
    }
}
pub(crate) fn suffix_c_type(gen: &Gen, suffix: &str) -> String {
    let t = suffix_type_name(gen, suffix);
    if gen.record_fields(&t).is_some() { format!("{}*", t) }
    else { c_type(match t.as_str() { "String" => Cat::Str, "Bool" => Cat::Bool, "F64" => Cat::Float, _ => Cat::Int }).to_string() }
}
pub(crate) fn cmp_name(rec: &str, field: &str) -> String {
    format!("laghu_cmp_{}_{}", rec.to_lowercase(), field.to_lowercase())
}

// Full compiler-chosen SoA stored layout (0.21.0 Phase 3
// consolidation): every List<Record> state field stores leaf nodes
// as columns (one array per record field, fanout 32) inside the
// persistent-vector trie. Structural sharing is unchanged: snapshot
// retains the root, mutation copies only the path, unchanged leaves
// are shared by node identity and unchanged string columns by
// LaghuStr identity. Row pointers are materialized views cached in
// the leaf (columns are authoritative); identity of a shared row is
// preserved across rebuilds so diff/shared-element verdicts keep
// their meaning. Serialization iterates rows in order, so the
// persisted format and descriptor migration are byte-compatible
// with the AoS layout (labelled in --explain-layout).
pub(crate) fn soa_pv(gen: &Gen, rec: &str) -> String {
    let pv = pv_type(rec);
    let rf = rec_fn(rec);
    let fields = gen.record_fields(rec).cloned().unwrap_or_default();
    let col_ty = |f: &Field| match cat_of_type(&f.ty) {
        Cat::Str => "LaghuStr*".to_string(),
        Cat::Float => "double".into(),
        Cat::Bool => "int".into(),
        _ => "long long".into(),
    };
    let mut out = String::new();
    let _ = writeln!(out, "// --- SoA stored layout: {} leaves are columns ---", pv);
    let _ = writeln!(out, "typedef struct {}Node {{ int ref; int level; int count;", pv);
    out.push_str("    union { struct ");
    out.push_str(&pv);
    out.push_str("Node* child[32]; struct {\n");
    for f in &fields {
        let _ = writeln!(out, "        {} {}[32];", col_ty(f), f.name);
    }
    let _ = writeln!(out, "        {}* rows[32]; /* materialized row views; columns authoritative */", rec);
    let _ = writeln!(out, "    }} leaf; }}; }} {}Node;", pv);
    let _ = writeln!(out, "typedef struct {{ {}Node* root; int len; int shift; }} {};", pv, pv);
    // slot helpers
    let _ = writeln!(out, "static void {}_slot_release({}Node* n, int i) {{", pv, pv);
    for f in &fields {
        if cat_of_type(&f.ty) == Cat::Str {
            let _ = writeln!(out, "    laghu_str_release(n->leaf.{}[i]); n->leaf.{}[i] = NULL;", f.name, f.name);
        }
    }
    let _ = writeln!(out, "    {}_release(n->leaf.rows[i]); n->leaf.rows[i] = NULL;\n}}", rf);
    let _ = writeln!(out, "static void {}_slot_store({}Node* n, int i, {}* item) {{", pv, pv, rec);
    for f in &fields {
        if cat_of_type(&f.ty) == Cat::Str {
            let _ = writeln!(out, "    n->leaf.{}[i] = item ? laghu_str_retain(item->{}) : laghu_str_new(\"\");", f.name, f.name);
        } else {
            let _ = writeln!(out, "    n->leaf.{}[i] = item ? item->{} : 0;", f.name, f.name);
        }
    }
    out.push_str("    n->leaf.rows[i] = item; /* ownership of the row view transfers */\n}\n");
    let eq_item: Vec<String> = fields.iter().map(|f| {
        if cat_of_type(&f.ty) == Cat::Str { format!("laghu_str_equal(n->leaf.{}[i], item->{})", f.name, f.name) }
        else { format!("n->leaf.{}[i] == item->{}", f.name, f.name) }
    }).collect();
    let _ = writeln!(out, "static int {}_slot_equal_item({}Node* n, int i, {}* item) {{ if (!item) return 0; return {}; }}",
        pv, pv, rec, if eq_item.is_empty() { "1".into() } else { eq_item.join(" && ") });
    let eq_slot: Vec<String> = fields.iter().map(|f| {
        if cat_of_type(&f.ty) == Cat::Str { format!("laghu_str_equal(a->leaf.{}[i], b->leaf.{}[i])", f.name, f.name) }
        else { format!("a->leaf.{}[i] == b->leaf.{}[i]", f.name, f.name) }
    }).collect();
    // Pointer-identity diff fast path (0.28.3 reclaim): a shared
    // materialized row view means every column is shared, so diff
    // skips the field-by-field compare for unchanged slots.
    let _ = writeln!(out, "static int {}_slot_equal_slot({}Node* a, {}Node* b, int i) {{ if (a->leaf.rows[i] && a->leaf.rows[i] == b->leaf.rows[i]) return 1; return {}; }}",
        pv, pv, pv, if eq_slot.is_empty() { "1".into() } else { eq_slot.join(" && ") });
    // node lifecycle
    out.push_str(&format!(r#"
static {pv}Node* {pv}_node_new(int level) {{
    {pv}Node* n = ({pv}Node*)laghu_xcalloc(1, sizeof({pv}Node));
    n->ref = 1; n->level = level; g_pv_live_nodes++; g_alloc_node++; return n; }}
static {pv}Node* {pv}_node_retain({pv}Node* n) {{ if (n) n->ref++; return n; }}
/* Column memcpy leaf copy (0.28.3 reclaim): mutation path-copy
   memcpys the whole node (columns + row views) instead of calloc
   zeroing ~1KB then per-element column assignments; only the
   refcount retains remain per pointer. */
static {pv}Node* {pv}_node_copy({pv}Node* n, int level) {{
    if (!n) return {pv}_node_new(level);
    {pv}Node* c = ({pv}Node*)laghu_xmalloc(sizeof({pv}Node));
    memcpy(c, n, sizeof({pv}Node)); c->ref = 1; c->level = level;
    g_pv_live_nodes++; g_alloc_node++; return c; }}
static void {pv}_node_release({pv}Node* n) {{
    if (!n || --n->ref != 0) return;
    if (n->level > 0) {{ for (int i = 0; i < n->count; i++) {pv}_node_release(n->child[i]); }}
    else {{ for (int i = 0; i < n->count; i++) {pv}_slot_release(n, i); }}
    free(n); g_pv_live_nodes--; g_free_node++; }}
static void {pv}_retain({pv}* pv) {{ {pv}_node_retain(pv->root); }}
static void {pv}_release({pv}* pv) {{
    {pv}_node_release(pv->root); pv->root = NULL; pv->len = 0; pv->shift = 0; }}
static void {pv}_assign({pv}* dst, {pv} src) {{
    {pv}_node_retain(src.root); {pv}_node_release(dst->root); *dst = src; }}
static int {pv}_len({pv}* pv) {{ return pv->len; }}
static {pv}Node* {pv}_leaf_at({pv}* pv, int idx) {{
    if (idx < 0 || idx >= pv->len || !pv->root) return NULL;
    {pv}Node* n = pv->root;
    for (int level = pv->shift; level > 0; level--)
        n = n->child[(idx >> (5 * level)) & 31];
    return n; }}
static {rec}* {pv}_get({pv}* pv, int idx) {{
    {pv}Node* n = {pv}_leaf_at(pv, idx);
    if (!n) return NULL;
    int i = idx & 31;
    if (!n->leaf.rows[i]) {{
        {rec}* r = ({rec}*)laghu_xmalloc(sizeof({rec})); r->ref = 1;
"#));
    for f in &fields {
        if cat_of_type(&f.ty) == Cat::Str {
            let _ = writeln!(out, "        r->{} = laghu_str_retain(n->leaf.{}[i]);", f.name, f.name);
        } else {
            let _ = writeln!(out, "        r->{} = n->leaf.{}[i];", f.name, f.name);
        }
    }
    out.push_str(&format!(r#"        g_{rf}_live++; g_alloc_rec++;
        n->leaf.rows[i] = r;
    }}
    return n->leaf.rows[i]; }}
static int {pv}_node_count({pv}Node* n) {{
    if (!n) {{ return 0; }}
    int total = 1;
    if (n->level > 0) for (int i = 0; i < n->count; i++) total += {pv}_node_count(n->child[i]);
    return total; }}
static int {pv}_shared_count({pv}Node* a, {pv}Node* b) {{
    if (!a || !b) return 0;
    if (a == b) return {pv}_node_count(a);
    if (a->level != b->level || a->level == 0) return 0;
    int total = 0; int m = a->count < b->count ? a->count : b->count;
    for (int i = 0; i < m; i++) total += {pv}_shared_count(a->child[i], b->child[i]);
    return total; }}
static int {pv}_diff_rec({pv}Node* a, {pv}Node* b, int level) {{
    if (a == b) return 0;
    if (level == 0) {{ int changed = 0;
        int ca = a ? a->count : 0; int cb = b ? b->count : 0;
        int m = ca > cb ? ca : cb;
        for (int i = 0; i < m; i++) {{
            if (i >= ca || i >= cb || !{pv}_slot_equal_slot(a, b, i)) changed++; }}
        return changed; }}
    int changed = 0;
    int ca = a ? a->count : 0; int cb = b ? b->count : 0;
    int m = ca > cb ? ca : cb;
    for (int i = 0; i < m; i++)
        changed += {pv}_diff_rec(i < ca ? a->child[i] : NULL, i < cb ? b->child[i] : NULL, level - 1);
    return changed; }}
static int {pv}_diff({pv}* a, {pv}* b) {{
    int level = a->shift > b->shift ? a->shift : b->shift;
    return {pv}_diff_rec(a->root, b->root, level); }}
static {pv}Node* {pv}_set_rec({pv}Node* n, int level, int idx, {rec}* item) {{
    /* In-place assignment for unshared nodes (0.30.3): a node with
       ref==1 is reachable from exactly one root, so mutating it
       cannot disturb a retained snapshot; path-copying it was pure
       churn (hand-written merge sort over a resident list paid a
       ~5KB SoA leaf copy per assignment). A shared node (ref>1)
       still path-copies and retains its children, which raises
       their refs, so uniqueness is checked level by level and a
       snapshot's leaves are never mutated through a copied root. */
    if (n && n->ref == 1) {{
        if (level == 0) {{
            int slot = idx & 31;
            if (slot < n->count) {pv}_slot_release(n, slot);
            {pv}_slot_store(n, slot, item);
            if (slot + 1 > n->count) n->count = slot + 1;
        }} else {{
            int slot = (idx >> (5 * level)) & 31;
            {pv}Node* old = slot < n->count ? n->child[slot] : NULL;
            {pv}Node* nc = {pv}_set_rec(old, level - 1, idx, item);
            if (nc != old && old) {pv}_node_release(old);
            n->child[slot] = nc;
            if (slot + 1 > n->count) n->count = slot + 1;
        }}
        return n;
    }}
    {pv}Node* c = {pv}_node_copy(n, level); g_pv_copied_nodes++;
    if (level == 0) {{
        if (n) {{ for (int i = 0; i < n->count; i++) {{
"#));
    for f in &fields {
        if cat_of_type(&f.ty) == Cat::Str {
            let _ = writeln!(out, "                laghu_str_retain(c->leaf.{}[i]);", f.name);
        }
    }
    out.push_str(&format!(r#"                {rf}_retain(c->leaf.rows[i]);
            }} }}
        int slot = idx & 31;
        if (slot < c->count) {pv}_slot_release(c, slot);
        {pv}_slot_store(c, slot, item);
        if (slot + 1 > c->count) c->count = slot + 1;
    }} else {{
        if (n) {{ for (int i = 0; i < n->count; i++) {pv}_node_retain(c->child[i]); }}
        int slot = (idx >> (5 * level)) & 31;
        {pv}Node* old = slot < c->count ? c->child[slot] : NULL;
        c->child[slot] = {pv}_set_rec(old, level - 1, idx, item);
        if (old) {pv}_node_release(old);
        if (slot + 1 > c->count) c->count = slot + 1;
    }}
    return c; }}
static int {pv}_set({pv}* pv, int idx, {rec}* item) {{
    if (idx < 0 || idx >= pv->len) {{ {rf}_release(item); return 0; }}
    {pv}Node* root = {pv}_set_rec(pv->root, pv->shift, idx, item);
    if (root != pv->root) {{ {pv}_node_release(pv->root); pv->root = root; }} return 1; }}
static void {pv}_append({pv}* pv, {rec}* item) {{
    int cap = 1; for (int i = 0; i <= pv->shift; i++) cap *= 32;
    if (!pv->root) {{ pv->shift = 0; cap = 32; }}
    else if (pv->len >= cap) {{
        {pv}Node* root = {pv}_node_new(pv->shift + 1);
        root->child[0] = pv->root; root->count = 1;
        pv->root = root; pv->shift++; }}
    {pv}Node* root = {pv}_set_rec(pv->root, pv->shift, pv->len, item);
    if (root != pv->root) {{ {pv}_node_release(pv->root); pv->root = root; }} pv->len++; }}
static {pv}Node* {pv}_build_rec({rec}** items, int n, int level) {{
    {pv}Node* node = {pv}_node_new(level);
    if (level == 0) {{ node->count = n;
        for (int i = 0; i < n; i++) {pv}_slot_store(node, i, items[i]);
        return node; }}
    int chunk = 1; for (int i = 0; i < level; i++) chunk *= 32;
    int done = 0;
    while (done < n) {{ int take = n - done < chunk ? n - done : chunk;
        node->child[node->count++] = {pv}_build_rec(items + done, take, level - 1);
        done += take; }}
    return node; }}
static {pv} {pv}_bulk({rec}** items, int n) {{
    {pv} pv; pv.root = NULL; pv.len = n; pv.shift = 0;
    if (n <= 0) {{ free(items); pv.len = 0; return pv; }}
    int cap = 32; while (cap < n) {{ cap *= 32; pv.shift++; }}
    pv.root = {pv}_build_rec(items, n, pv.shift);
    free(items); return pv; }}
static {pv}Node* {pv}_node_at({pv}* pv, int level, int offset) {{
    if (!pv->root || offset < 0 || offset >= pv->len || level > pv->shift) return NULL;
    {pv}Node* n = pv->root;
    for (int l = pv->shift; l > level; l--) {{
        int slot = (offset >> (5 * l)) & 31;
        if (slot >= n->count) return NULL;
        n = n->child[slot]; }}
    return n; }}
static {pv}Node* {pv}_build_reuse_rec({rec}** items, int n, int level, {pv}* old, int offset) {{
    int chunk = 1; for (int i = 0; i < level; i++) chunk *= 32; chunk *= 32;
    {pv}Node* oldnode = {pv}_node_at(old, level, offset);
    if (oldnode) {{ int old_count = old->len - offset < chunk ? old->len - offset : chunk;
        if (old_count == n) {{ int same = 1;
            if (level == 0) {{
                for (int i = 0; i < n; i++)
                    if (!{pv}_slot_equal_item(oldnode, i, items[i])) {{ same = 0; break; }}
            }} else {{
                for (int i = 0; i < n; i++)
                    if (!{rf}_equal(items[i], {pv}_get(old, offset + i))) {{ same = 0; break; }}
            }}
            if (same) {{ for (int i = 0; i < n; i++) {rf}_release(items[i]);
                return {pv}_node_retain(oldnode); }} }} }}
    {pv}Node* node = {pv}_node_new(level); g_pv_copied_nodes++;
    if (level == 0) {{ node->count = n;
        for (int i = 0; i < n; i++) {pv}_slot_store(node, i, items[i]);
        return node; }}
    int sub = chunk / 32; int done = 0;
    while (done < n) {{ int take = n - done < sub ? n - done : sub;
        node->child[node->count++] =
            {pv}_build_reuse_rec(items + done, take, level - 1, old, offset + done);
        done += take; }}
    return node; }}
static void {pv}_rebuild({pv}* pv, {rec}** items, int n) {{
    {pv} old = *pv;
    if (n <= 0) {{ free(items); pv->root = NULL; pv->len = 0; pv->shift = 0;
        {pv}_node_release(old.root); return; }}
    int shift = 0; int cap = 32; while (cap < n) {{ cap *= 32; shift++; }}
    pv->root = {pv}_build_reuse_rec(items, n, shift, &old, 0);
    pv->len = n; pv->shift = shift; free(items);
    {pv}_node_release(old.root); }}
static int {pv}_remove({pv}* pv, int idx) {{
    if (idx < 0 || idx >= pv->len) {{ g_pv_oob_noops++; return 0; }}
    int n = pv->len - 1;
    {rec}** items = ({rec}**)laghu_xmalloc(sizeof({rec}*) * (size_t)(n > 0 ? n : 1));
    int m = 0;
    for (int i = 0; i < pv->len; i++) if (i != idx) items[m++] = {rf}_retain({pv}_get(pv, i));
    {pv}_rebuild(pv, items, n); return 1; }}
static int {pv}_insert({pv}* pv, int idx, {rec}* item) {{
    if (idx < 0 || idx > pv->len) {{ {rf}_release(item); g_pv_oob_noops++; return 0; }}
    int n = pv->len + 1;
    {rec}** items = ({rec}**)laghu_xmalloc(sizeof({rec}*) * (size_t)n);
    int m = 0;
    for (int i = 0; i <= pv->len; i++) {{
        if (i == idx) items[m++] = item;
        if (i < pv->len) items[m++] = {rf}_retain({pv}_get(pv, i)); }}
    {pv}_rebuild(pv, items, n); return 1; }}
static void {pv}_sort_rec({rec}** items, {rec}** tmp, int lo, int hi,
        int (*cmp)({rec}*, {rec}*)) {{
    if (hi - lo < 2) return;
    int mid = lo + (hi - lo) / 2;
    {pv}_sort_rec(items, tmp, lo, mid, cmp);
    {pv}_sort_rec(items, tmp, mid, hi, cmp);
    int i = lo, j = mid, k = lo;
    while (i < mid && j < hi) tmp[k++] = cmp(items[i], items[j]) <= 0 ? items[i++] : items[j++];
    while (i < mid) tmp[k++] = items[i++];
    while (j < hi) tmp[k++] = items[j++];
    for (i = lo; i < hi; i++) items[i] = tmp[i]; }}
static int {pv}_sort_cmp({pv}* pv, int (*cmp)({rec}*, {rec}*)) {{
    int n = pv->len; if (n < 2) return n;
    {rec}** items = ({rec}**)laghu_xmalloc(sizeof({rec}*) * (size_t)n);
    {rec}** tmp = ({rec}**)laghu_xmalloc(sizeof({rec}*) * (size_t)n);
    for (int i = 0; i < n; i++) items[i] = {rf}_retain({pv}_get(pv, i));
    {pv}_sort_rec(items, tmp, 0, n, cmp); free(tmp);
    {pv}_rebuild(pv, items, n); return n; }}
static int {pv}_shared_elements({pv}* a, {pv}* b) {{
    int m = a->len < b->len ? a->len : b->len; int shared = 0;
    for (int i = 0; i < m; i++)
        if ({pv}_get(a, i) == {pv}_get(b, i)) shared++;
    return shared; }}
static long long {pv}_column_bytes({pv}* pv) {{
    return (long long)pv->len * (long long)sizeof({pv}Node) / 32; }}
"#));
    // Direct column scans for numeric fields: traverse leaves and
    // read only that field's column array (no row materialization).
    for f in &fields {
        if matches!(cat_of_type(&f.ty), Cat::Int | Cat::Bool) {
            out.push_str(&format!(r#"
static long long {pv}_scan_{fname}_rec({pv}Node* n, long long mod, long long* sum) {{
    if (!n) return 0;
    if (n->level > 0) {{ for (int i = 0; i < n->count; i++) {pv}_scan_{fname}_rec(n->child[i], mod, sum); return *sum; }}
    for (int i = 0; i < n->count; i++) {{
        long long v = (long long)n->leaf.{fname}[i];
        if (mod == 0 || v % mod == 0) *sum += v;
    }}
    return *sum; }}
static long long {pv}_scan_{fname}({pv}* pv, long long mod) {{
    long long sum = 0; return {pv}_scan_{fname}_rec(pv->root, mod, &sum); }}
"#, fname = f.name));
        }
    }
    out
}

pub(crate) fn pv_runtime(gen: &Gen) -> String {
    if !gen.has_lists() && !gen.has_maps() && !gen.has_sets() && gen.records.is_empty() { return String::new(); }
    let mut out = String::new();
    out.push_str(r#"
// --- Laghu collections runtime: persistent vectors + CoW strings ---
static long long g_pv_live_nodes = 0;
static long long g_pv_copied_nodes = 0;
static long long g_pv_oob_noops = 0; /* out-of-range remove/insert: counted no-op (Phase 1.2) */
static long long g_str_live = 0;
/* Allocation accounting (0.11.0): allocs/frees per category so Lab can
   prove live counters return to baseline after a workload. */
static long long g_alloc_str = 0, g_free_str = 0;
static long long g_alloc_node = 0, g_free_node = 0;
static long long g_alloc_rec = 0, g_free_rec = 0;

typedef struct LaghuStr {
    int ref;
    int len;
    char small[32]; /* inline small-string: len < 32, no heap buffer */
    char* heap;     /* non-NULL only for longer strings */
} LaghuStr;
static LaghuStr* laghu_str_new(const char* s) {
    if (!s) s = "";
    LaghuStr* r = (LaghuStr*)laghu_xmalloc(sizeof(LaghuStr));
    r->ref = 1; r->len = (int)strlen(s); r->heap = NULL;
    if (r->len < 32) { memcpy(r->small, s, (size_t)r->len + 1); }
    else { r->heap = (char*)laghu_xmalloc((size_t)r->len + 1); memcpy(r->heap, s, (size_t)r->len + 1); r->small[0] = 0; }
    g_str_live++; g_alloc_str++;
    return r;
}
static LaghuStr* laghu_str_retain(LaghuStr* s) { if (s) s->ref++; return s; }
static void laghu_str_release(LaghuStr* s) {
    if (s && --s->ref == 0) { free(s->heap); free(s); g_str_live--; g_free_str++; }
}
static const char* laghu_str_cstr(LaghuStr* s) { return s ? (s->heap ? s->heap : s->small) : ""; }
static int laghu_str_equal(LaghuStr* a, LaghuStr* b) {
    if (a == b) return 1;
    if (!a || !b || a->len != b->len) return 0;
    return strcmp(laghu_str_cstr(a), laghu_str_cstr(b)) == 0;
}
static long long laghu_int_copy(long long v) { return v; }
static void laghu_int_release(long long v) { (void)v; }
static int laghu_int_equal(long long a, long long b) { return a == b; }

"#);
    // Record element types: refcounted CoW objects.
    for (name, fields, _layout) in &gen.records {
        let rf = rec_fn(name);
        let _ = writeln!(out, "typedef struct {} {{", name);
        out.push_str("    int ref;\n");
        for f in fields {
            match cat_of_type(&f.ty) {
                Cat::Str => { let _ = writeln!(out, "    LaghuStr* {};", f.name); }
                Cat::Float => { let _ = writeln!(out, "    double {};", f.name); }
                Cat::Bool => { let _ = writeln!(out, "    int {};", f.name); }
                _ => { let _ = writeln!(out, "    long long {};", f.name); }
            }
        }
        let _ = writeln!(out, "}} {};", name);
        let _ = writeln!(out, "static long long g_{}_live = 0;", rf);
        let params: Vec<String> = fields.iter().map(|f| match cat_of_type(&f.ty) {
            Cat::Str => format!("const char* {}", f.name),
            Cat::Float => format!("double {}", f.name),
            Cat::Bool => format!("int {}", f.name),
            _ => format!("long long {}", f.name),
        }).collect();
        let _ = writeln!(out, "static {}* {}_new({}) {{", name, rf,
            if params.is_empty() { "void".into() } else { params.join(", ") });
        let _ = writeln!(out, "    {}* r = ({}*)laghu_xmalloc(sizeof({})); r->ref = 1;", name, name, name);
        for f in fields {
            if cat_of_type(&f.ty) == Cat::Str {
                let _ = writeln!(out, "    r->{} = laghu_str_new({});", f.name, f.name);
            } else {
                let _ = writeln!(out, "    r->{} = {};", f.name, f.name);
            }
        }
        let _ = writeln!(out, "    g_{}_live++; g_alloc_rec++; return r;\n}}", rf);
        let _ = writeln!(out, "static {}* {}_retain({}* r) {{ if (r) r->ref++; return r; }}", name, rf, name);
        let _ = writeln!(out, "static void {}_release({}* r) {{ if (r && --r->ref == 0) {{", rf, name);
        for f in fields {
            if cat_of_type(&f.ty) == Cat::Str {
                let _ = writeln!(out, "    laghu_str_release(r->{});", f.name);
            }
        }
        let _ = writeln!(out, "    free(r); g_{}_live--; g_free_rec++; }} }}", rf);
        // Copy-on-write clone: shares string fields by retain.
        let _ = writeln!(out, "static {}* {}_clone({}* r) {{ if (!r) return NULL;", name, rf, name);
        let _ = writeln!(out, "    {}* c = ({}*)laghu_xmalloc(sizeof({})); *c = *r; c->ref = 1;", name, name, name);
        for f in fields {
            if cat_of_type(&f.ty) == Cat::Str {
                let _ = writeln!(out, "    laghu_str_retain(c->{});", f.name);
            }
        }
        let _ = writeln!(out, "    g_{}_live++; g_alloc_rec++; return c;\n}}", rf);
        let eq: Vec<String> = fields.iter().map(|f| {
            if cat_of_type(&f.ty) == Cat::Str { format!("laghu_str_equal(a->{}, b->{})", f.name, f.name) }
            else { format!("a->{} == b->{}", f.name, f.name) }
        }).collect();
        let _ = writeln!(out, "static int {}_equal({}* a, {}* b) {{ if (a == b) return 1; if (!a || !b) return 0; return {}; }}",
            rf, name, name, if eq.is_empty() { "1".into() } else { eq.join(" && ") });
    }
    out.push_str(r#"
#define LAGHU_PV_DEFINE(PREFIX, ITEM, COPY_ITEM, RELEASE_ITEM, ITEM_EQUAL) \
typedef struct PREFIX##Node { int ref; int level; int count; \
    union { struct PREFIX##Node* child[32]; ITEM items[32]; }; } PREFIX##Node; \
typedef struct { PREFIX##Node* root; int len; int shift; } PREFIX; \
static PREFIX##Node* PREFIX##_node_new(int level) { \
    PREFIX##Node* n = (PREFIX##Node*)laghu_xcalloc(1, sizeof(PREFIX##Node)); \
    n->ref = 1; n->level = level; g_pv_live_nodes++; g_alloc_node++; return n; } \
static PREFIX##Node* PREFIX##_node_retain(PREFIX##Node* n) { if (n) n->ref++; return n; } \
static void PREFIX##_node_release(PREFIX##Node* n) { \
    if (!n || --n->ref != 0) return; \
    if (n->level > 0) { for (int i = 0; i < n->count; i++) PREFIX##_node_release(n->child[i]); } \
    else { for (int i = 0; i < n->count; i++) RELEASE_ITEM(n->items[i]); } \
    free(n); g_pv_live_nodes--; g_free_node++; } \
static void PREFIX##_retain(PREFIX* pv) { PREFIX##_node_retain(pv->root); } \
static void PREFIX##_release(PREFIX* pv) { \
    PREFIX##_node_release(pv->root); pv->root = NULL; pv->len = 0; pv->shift = 0; } \
static void PREFIX##_assign(PREFIX* dst, PREFIX src) { \
    PREFIX##_node_retain(src.root); PREFIX##_node_release(dst->root); *dst = src; } \
static int PREFIX##_len(PREFIX* pv) { return pv->len; } \
static ITEM PREFIX##_get(PREFIX* pv, int idx) { \
    if (idx < 0 || idx >= pv->len || !pv->root) return (ITEM)0; \
    PREFIX##Node* n = pv->root; \
    for (int level = pv->shift; level > 0; level--) \
        n = n->child[(idx >> (5 * level)) & 31]; \
    return n->items[idx & 31]; } \
static int PREFIX##_node_count(PREFIX##Node* n) { \
    if (!n) { return 0; } int total = 1; \
    if (n->level > 0) for (int i = 0; i < n->count; i++) total += PREFIX##_node_count(n->child[i]); \
    return total; } \
static int PREFIX##_shared_count(PREFIX##Node* a, PREFIX##Node* b) { \
    if (!a || !b) return 0; \
    if (a == b) return PREFIX##_node_count(a); \
    if (a->level != b->level || a->level == 0) return 0; \
    int total = 0; int m = a->count < b->count ? a->count : b->count; \
    for (int i = 0; i < m; i++) total += PREFIX##_shared_count(a->child[i], b->child[i]); \
    return total; } \
static int PREFIX##_diff_rec(PREFIX##Node* a, PREFIX##Node* b, int level) { \
    if (a == b) return 0; \
    if (level == 0) { int changed = 0; \
        int ca = a ? a->count : 0; int cb = b ? b->count : 0; \
        int m = ca > cb ? ca : cb; \
        for (int i = 0; i < m; i++) { \
            if (i >= ca || i >= cb || !ITEM_EQUAL(a->items[i], b->items[i])) changed++; } \
        return changed; } \
    int changed = 0; \
    int ca = a ? a->count : 0; int cb = b ? b->count : 0; \
    int m = ca > cb ? ca : cb; \
    for (int i = 0; i < m; i++) \
        changed += PREFIX##_diff_rec(i < ca ? a->child[i] : NULL, i < cb ? b->child[i] : NULL, level - 1); \
    return changed; } \
static int PREFIX##_diff(PREFIX* a, PREFIX* b) { \
    int level = a->shift > b->shift ? a->shift : b->shift; \
    return PREFIX##_diff_rec(a->root, b->root, level); } \
static PREFIX##Node* PREFIX##_set_rec(PREFIX##Node* n, int level, int idx, ITEM item) { \
    /* In-place assignment for unshared nodes (0.30.3): ref==1 is \
       reachable from one root only; shared nodes path-copy below \
       and retain children, so snapshots are never mutated. */ \
    if (n && n->ref == 1) { \
        if (level == 0) { \
            int slot = idx & 31; \
            if (slot < n->count) RELEASE_ITEM(n->items[slot]); \
            n->items[slot] = item; \
            if (slot + 1 > n->count) n->count = slot + 1; \
        } else { \
            int slot = (idx >> (5 * level)) & 31; \
            PREFIX##Node* old = slot < n->count ? n->child[slot] : NULL; \
            PREFIX##Node* nc = PREFIX##_set_rec(old, level - 1, idx, item); \
            if (nc != old && old) PREFIX##_node_release(old); \
            n->child[slot] = nc; \
            if (slot + 1 > n->count) n->count = slot + 1; \
        } \
        return n; \
    } \
    PREFIX##Node* c = PREFIX##_node_new(level); g_pv_copied_nodes++; \
    if (n) { int ref = c->ref; *c = *n; c->ref = ref; } \
    if (level == 0) { \
        for (int i = 0; i < c->count; i++) COPY_ITEM(c->items[i]); \
        int slot = idx & 31; \
        if (slot < c->count) RELEASE_ITEM(c->items[slot]); \
        c->items[slot] = item; \
        if (slot + 1 > c->count) c->count = slot + 1; \
    } else { \
        for (int i = 0; i < c->count; i++) PREFIX##_node_retain(c->child[i]); \
        int slot = (idx >> (5 * level)) & 31; \
        PREFIX##Node* old = slot < c->count ? c->child[slot] : NULL; \
        c->child[slot] = PREFIX##_set_rec(old, level - 1, idx, item); \
        if (old) PREFIX##_node_release(old); \
        if (slot + 1 > c->count) c->count = slot + 1; \
    } \
    return c; } \
static int PREFIX##_set(PREFIX* pv, int idx, ITEM item) { \
    if (idx < 0 || idx >= pv->len) { RELEASE_ITEM(item); return 0; } \
    PREFIX##Node* root = PREFIX##_set_rec(pv->root, pv->shift, idx, item); \
    if (root != pv->root) { PREFIX##_node_release(pv->root); pv->root = root; } return 1; } \
static void PREFIX##_append(PREFIX* pv, ITEM item) { \
    int cap = 1; for (int i = 0; i <= pv->shift; i++) cap *= 32; \
    if (!pv->root) { pv->shift = 0; cap = 32; } \
    else if (pv->len >= cap) { \
        PREFIX##Node* root = PREFIX##_node_new(pv->shift + 1); \
        root->child[0] = pv->root; root->count = 1; \
        pv->root = root; pv->shift++; } \
    PREFIX##Node* root = PREFIX##_set_rec(pv->root, pv->shift, pv->len, item); \
    if (root != pv->root) { PREFIX##_node_release(pv->root); pv->root = root; } pv->len++; } \
static PREFIX##Node* PREFIX##_build_rec(ITEM* items, int n, int level) { \
    PREFIX##Node* node = PREFIX##_node_new(level); \
    if (level == 0) { node->count = n; \
        for (int i = 0; i < n; i++) node->items[i] = items[i]; \
        return node; } \
    int chunk = 1; for (int i = 0; i < level; i++) chunk *= 32; \
    int done = 0; \
    while (done < n) { int take = n - done < chunk ? n - done : chunk; \
        node->child[node->count++] = PREFIX##_build_rec(items + done, take, level - 1); \
        done += take; } \
    return node; } \
static PREFIX PREFIX##_bulk(ITEM* items, int n) { \
    PREFIX pv; pv.root = NULL; pv.len = n; pv.shift = 0; \
    if (n <= 0) { free(items); pv.len = 0; return pv; } \
    int cap = 32; while (cap < n) { cap *= 32; pv.shift++; } \
    pv.root = PREFIX##_build_rec(items, n, pv.shift); \
    free(items); return pv; } \
static PREFIX##Node* PREFIX##_node_at(PREFIX* pv, int level, int offset) { \
    if (!pv->root || offset < 0 || offset >= pv->len || level > pv->shift) return NULL; \
    PREFIX##Node* n = pv->root; \
    for (int l = pv->shift; l > level; l--) { \
        int slot = (offset >> (5 * l)) & 31; \
        if (slot >= n->count) return NULL; \
        n = n->child[slot]; } \
    return n; } \
static PREFIX##Node* PREFIX##_build_reuse_rec(ITEM* items, int n, int level, PREFIX* old, int offset) { \
    int chunk = 1; for (int i = 0; i < level; i++) chunk *= 32; chunk *= 32; \
    PREFIX##Node* oldnode = PREFIX##_node_at(old, level, offset); \
    if (oldnode) { int old_count = old->len - offset < chunk ? old->len - offset : chunk; \
        if (old_count == n) { int same = 1; \
            for (int i = 0; i < n; i++) \
                if (!ITEM_EQUAL(items[i], PREFIX##_get(old, offset + i))) { same = 0; break; } \
            if (same) { for (int i = 0; i < n; i++) RELEASE_ITEM(items[i]); \
                return PREFIX##_node_retain(oldnode); } } } \
    PREFIX##Node* node = PREFIX##_node_new(level); g_pv_copied_nodes++; \
    if (level == 0) { node->count = n; \
        for (int i = 0; i < n; i++) node->items[i] = items[i]; \
        return node; } \
    int sub = chunk / 32; int done = 0; \
    while (done < n) { int take = n - done < sub ? n - done : sub; \
        node->child[node->count++] = \
            PREFIX##_build_reuse_rec(items + done, take, level - 1, old, offset + done); \
        done += take; } \
    return node; } \
static void PREFIX##_rebuild(PREFIX* pv, ITEM* items, int n) { \
    /* Bulk rebuild sharing elements (Phase 1.2): unchanged aligned \
       subtrees of the old vector are retained by identity (structural \
       sharing); only genuinely new trie nodes count as copiedNodes. \
       items[] ownership transfers (retained elements or fresh map \
       results); a reused subtree releases its duplicate retains. */ \
    PREFIX old = *pv; \
    if (n <= 0) { free(items); pv->root = NULL; pv->len = 0; pv->shift = 0; \
        PREFIX##_node_release(old.root); return; } \
    int shift = 0; int cap = 32; while (cap < n) { cap *= 32; shift++; } \
    pv->root = PREFIX##_build_reuse_rec(items, n, shift, &old, 0); \
    pv->len = n; pv->shift = shift; free(items); \
    PREFIX##_node_release(old.root); } \
static int PREFIX##_remove(PREFIX* pv, int idx) { \
    if (idx < 0 || idx >= pv->len) { g_pv_oob_noops++; return 0; } \
    int n = pv->len - 1; \
    ITEM* items = (ITEM*)laghu_xmalloc(sizeof(ITEM) * (size_t)(n > 0 ? n : 1)); \
    int m = 0; \
    for (int i = 0; i < pv->len; i++) if (i != idx) { \
        ITEM it = PREFIX##_get(pv, i); COPY_ITEM(it); items[m++] = it; } \
    PREFIX##_rebuild(pv, items, n); return 1; } \
static int PREFIX##_insert(PREFIX* pv, int idx, ITEM item) { \
    if (idx < 0 || idx > pv->len) { RELEASE_ITEM(item); g_pv_oob_noops++; return 0; } \
    int n = pv->len + 1; \
    ITEM* items = (ITEM*)laghu_xmalloc(sizeof(ITEM) * (size_t)n); \
    int m = 0; \
    for (int i = 0; i <= pv->len; i++) { \
        if (i == idx) items[m++] = item; \
        if (i < pv->len) { ITEM it = PREFIX##_get(pv, i); COPY_ITEM(it); items[m++] = it; } } \
    PREFIX##_rebuild(pv, items, n); return 1; } \
static void PREFIX##_sort_rec(ITEM* items, ITEM* tmp, int lo, int hi, \
        int (*cmp)(ITEM, ITEM)) { \
    if (hi - lo < 2) return; \
    int mid = lo + (hi - lo) / 2; \
    PREFIX##_sort_rec(items, tmp, lo, mid, cmp); \
    PREFIX##_sort_rec(items, tmp, mid, hi, cmp); \
    int i = lo, j = mid, k = lo; \
    while (i < mid && j < hi) tmp[k++] = cmp(items[i], items[j]) <= 0 ? items[i++] : items[j++]; \
    while (i < mid) tmp[k++] = items[i++]; \
    while (j < hi) tmp[k++] = items[j++]; \
    for (i = lo; i < hi; i++) items[i] = tmp[i]; } \
static int PREFIX##_sort_cmp(PREFIX* pv, int (*cmp)(ITEM, ITEM)) { \
    int n = pv->len; if (n < 2) return n; \
    ITEM* items = (ITEM*)laghu_xmalloc(sizeof(ITEM) * (size_t)n); \
    ITEM* tmp = (ITEM*)laghu_xmalloc(sizeof(ITEM) * (size_t)n); \
    for (int i = 0; i < n; i++) { ITEM it = PREFIX##_get(pv, i); COPY_ITEM(it); items[i] = it; } \
    PREFIX##_sort_rec(items, tmp, 0, n, cmp); free(tmp); \
    PREFIX##_rebuild(pv, items, n); return n; } \
static int PREFIX##_shared_elements(PREFIX* a, PREFIX* b) { \
    /* Elements of b that are pointer/value-identical to an element \
       of a at any position is O(n^2); positional identity is the \
       honest cheap measure and matches the diff fast path. For \
       reorder ops the Lab verdict also counts retained pointers \
       directly. */ \
    int m = a->len < b->len ? a->len : b->len; int shared = 0; \
    for (int i = 0; i < m; i++) \
        if (PREFIX##_get(a, i) == PREFIX##_get(b, i)) shared++; \
    return shared; }

"#);
    // Instantiate for each distinct element type used by state fields.
    let mut elems: Vec<String> = Vec::new();
    for f in &gen.fields {
        if let Some(e) = gen.field_elem(&f.name).or_else(|| gen.field_set(&f.name)) {
            if !elems.contains(&e) { elems.push(e); }
        }
    }
    for e in gen.arena_list_elems() { if !elems.contains(&e) { elems.push(e); } }
    for e in &elems {
        let (item, copy, rel, eq) = match e.as_str() {
            "String" => ("LaghuStr*".to_string(), "laghu_str_retain".into(), "laghu_str_release".into(), "laghu_str_equal".into()),
            "Int" => ("long long".into(), "laghu_int_copy".into(), "laghu_int_release".into(), "laghu_int_equal".into()),
            other => (format!("{}*", other), format!("{}_retain", rec_fn(other)),
                      format!("{}_release", rec_fn(other)), format!("{}_equal", rec_fn(other))),
        };
        if gen.record_fields(e).is_some() {
            out.push_str(&soa_pv(gen, e));
        } else {
            let _ = writeln!(out, "LAGHU_PV_DEFINE({}, {}, {}, {}, {})", pv_type(e), item, copy, rel, eq);
        }
        // Phase 1.2: comparators + filter/map wrappers per element
        // type. filter/map take the Laghu named function directly:
        // (item: T) -> Bool / (item: T) -> T, pure by checker E3105.
        // Record map results are owned references (constructor or
        // clone); String map results are copied into CoW strings.
        let pv = pv_type(e);
        match e.as_str() {
            "String" => {
                out.push_str("static int laghu_cmp_string(LaghuStr* a, LaghuStr* b) { return strcmp(laghu_str_cstr(a), laghu_str_cstr(b)); }\n");
                out.push_str(&format!("static int {pv}_filter({pv}* pv, int (*pred)(const char*)) {{ int n = pv->len; LaghuStr** items = (LaghuStr**)laghu_xmalloc(sizeof(LaghuStr*) * (size_t)(n > 0 ? n : 1)); int m = 0; for (int i = 0; i < n; i++) {{ LaghuStr* it = {pv}_get(pv, i); if (pred(laghu_str_cstr(it))) {{ laghu_str_retain(it); items[m++] = it; }} }} {pv}_rebuild(pv, items, m); return m; }}\n"));
                out.push_str(&format!("static int {pv}_map({pv}* pv, const char* (*fn)(const char*)) {{ int n = pv->len; LaghuStr** items = (LaghuStr**)laghu_xmalloc(sizeof(LaghuStr*) * (size_t)(n > 0 ? n : 1)); for (int i = 0; i < n; i++) items[i] = laghu_str_new(fn(laghu_str_cstr({pv}_get(pv, i)))); {pv}_rebuild(pv, items, n); return n; }}\n"));
                out.push_str(&format!("static _Thread_local long long (*g_{pv}_sort_fn)(const char*, const char*) = NULL; static int {pv}_sort_adapt(LaghuStr* a, LaghuStr* b) {{ long long r = g_{pv}_sort_fn(laghu_str_cstr(a), laghu_str_cstr(b)); return (r > 0) - (r < 0); }} static int {pv}_sort_with({pv}* pv, long long (*fn)(const char*, const char*)) {{ g_{pv}_sort_fn = fn; int n = {pv}_sort_cmp(pv, {pv}_sort_adapt); g_{pv}_sort_fn = NULL; return n; }} static _Thread_local long long (*g_{pv}_sort_ctx_fn)(void*, const char*, const char*) = NULL; static _Thread_local void* g_{pv}_sort_ctx = NULL; static int {pv}_sort_ctx_adapt(LaghuStr* a, LaghuStr* b) {{ long long r = g_{pv}_sort_ctx_fn(g_{pv}_sort_ctx, laghu_str_cstr(a), laghu_str_cstr(b)); return (r > 0) - (r < 0); }} static int {pv}_sort_with_ctx({pv}* pv, long long (*fn)(void*, const char*, const char*), void* ctx) {{ g_{pv}_sort_ctx_fn = fn; g_{pv}_sort_ctx = ctx; int n = {pv}_sort_cmp(pv, {pv}_sort_ctx_adapt); g_{pv}_sort_ctx_fn = NULL; g_{pv}_sort_ctx = NULL; return n; }}\n"));
            }
            "Int" => {
                out.push_str("static int laghu_cmp_int(long long a, long long b) { return (a > b) - (a < b); }\n");
                out.push_str(&format!("static int {pv}_filter({pv}* pv, int (*pred)(long long)) {{ int n = pv->len; long long* items = (long long*)laghu_xmalloc(sizeof(long long) * (size_t)(n > 0 ? n : 1)); int m = 0; for (int i = 0; i < n; i++) {{ long long it = {pv}_get(pv, i); if (pred(it)) items[m++] = it; }} {pv}_rebuild(pv, items, m); return m; }}\n"));
                out.push_str(&format!("static int {pv}_map({pv}* pv, long long (*fn)(long long)) {{ int n = pv->len; long long* items = (long long*)laghu_xmalloc(sizeof(long long) * (size_t)(n > 0 ? n : 1)); for (int i = 0; i < n; i++) items[i] = fn({pv}_get(pv, i)); {pv}_rebuild(pv, items, n); return n; }}\n"));
                out.push_str(&format!("static _Thread_local long long (*g_{pv}_sort_fn)(long long, long long) = NULL; static int {pv}_sort_adapt(long long a, long long b) {{ long long r = g_{pv}_sort_fn(a, b); return (r > 0) - (r < 0); }} static int {pv}_sort_with({pv}* pv, long long (*fn)(long long, long long)) {{ g_{pv}_sort_fn = fn; int n = {pv}_sort_cmp(pv, {pv}_sort_adapt); g_{pv}_sort_fn = NULL; return n; }} static _Thread_local long long (*g_{pv}_sort_ctx_fn)(void*, long long, long long) = NULL; static _Thread_local void* g_{pv}_sort_ctx = NULL; static int {pv}_sort_ctx_adapt(long long a, long long b) {{ long long r = g_{pv}_sort_ctx_fn(g_{pv}_sort_ctx, a, b); return (r > 0) - (r < 0); }} static int {pv}_sort_with_ctx({pv}* pv, long long (*fn)(void*, long long, long long), void* ctx) {{ g_{pv}_sort_ctx_fn = fn; g_{pv}_sort_ctx = ctx; int n = {pv}_sort_cmp(pv, {pv}_sort_ctx_adapt); g_{pv}_sort_ctx_fn = NULL; g_{pv}_sort_ctx = NULL; return n; }}\n"));
            }
            other => {
                let rf = rec_fn(other);
                if let Some(rfs) = gen.record_fields(other).cloned() {
                    for rfld in &rfs {
                        let cmp = cmp_name(other, &rfld.name);
                        match cat_of_type(&rfld.ty) {
                            Cat::Str => { let _ = writeln!(out, "static int {}({}* a, {}* b) {{ return strcmp(laghu_str_cstr(a->{}), laghu_str_cstr(b->{})); }}", cmp, other, other, rfld.name, rfld.name); }
                            _ => { let _ = writeln!(out, "static int {}({}* a, {}* b) {{ return (a->{} > b->{}) - (a->{} < b->{}); }}", cmp, other, other, rfld.name, rfld.name, rfld.name, rfld.name); }
                        }
                    }
                }
                out.push_str(&format!("static int {pv}_filter({pv}* pv, int (*pred)({other}*)) {{ int n = pv->len; {other}** items = ({other}**)laghu_xmalloc(sizeof({other}*) * (size_t)(n > 0 ? n : 1)); int m = 0; for (int i = 0; i < n; i++) {{ {other}* it = {pv}_get(pv, i); if (pred(it)) {{ {rf}_retain(it); items[m++] = it; }} }} {pv}_rebuild(pv, items, m); return m; }}\n"));
                out.push_str(&format!("static int {pv}_map({pv}* pv, {other}* (*fn)({other}*)) {{ int n = pv->len; {other}** items = ({other}**)laghu_xmalloc(sizeof({other}*) * (size_t)(n > 0 ? n : 1)); for (int i = 0; i < n; i++) {{ {other}* it = {pv}_get(pv, i); {other}* r = fn(it); items[i] = r ? r : {rf}_clone(it); }} {pv}_rebuild(pv, items, n); return n; }}\n"));
                out.push_str(&format!("static _Thread_local long long (*g_{pv}_sort_fn)({other}*, {other}*) = NULL; static int {pv}_sort_adapt({other}* a, {other}* b) {{ long long r = g_{pv}_sort_fn(a, b); return (r > 0) - (r < 0); }} static int {pv}_sort_with({pv}* pv, long long (*fn)({other}*, {other}*)) {{ g_{pv}_sort_fn = fn; int n = {pv}_sort_cmp(pv, {pv}_sort_adapt); g_{pv}_sort_fn = NULL; return n; }} static _Thread_local long long (*g_{pv}_sort_ctx_fn)(void*, {other}*, {other}*) = NULL; static _Thread_local void* g_{pv}_sort_ctx = NULL; static int {pv}_sort_ctx_adapt({other}* a, {other}* b) {{ long long r = g_{pv}_sort_ctx_fn(g_{pv}_sort_ctx, a, b); return (r > 0) - (r < 0); }} static int {pv}_sort_with_ctx({pv}* pv, long long (*fn)(void*, {other}*, {other}*), void* ctx) {{ g_{pv}_sort_ctx_fn = fn; g_{pv}_sort_ctx = ctx; int n = {pv}_sort_cmp(pv, {pv}_sort_ctx_adapt); g_{pv}_sort_ctx_fn = NULL; g_{pv}_sort_ctx = NULL; return n; }}\n"));
            }
        }
    }
    if gen.has_maps() {
        // Map<K, V> runtime (0.24.0): entries are refcounted CoW
        // objects in the same persistent-vector trie as lists, so a
        // retained snapshot shares every unchanged node and set()
        // path-copies only the leaf path. The entry caches its key
        // hash (0.28.2), so index rebuilds never rehash keys and a
        // probe mismatch skips strcmp. Keys are not interned: the
        // lookup string stays the caller's, labelled in the verdict.
        out.push_str(r#"
typedef struct LaghuMapEntry {
    int ref;
    LaghuStr* key;
    long long value;
    LaghuStr* svalue;
    unsigned long long hash;
} LaghuMapEntry;
static long long g_laghu_map_entry_live = 0;
static long long g_map_missing_gets = 0;
static long long g_map_missing_removes = 0;
static LaghuMapEntry* laghu_map_entry_new(const char* key, long long value, const char* svalue, unsigned long long hash) {
    LaghuMapEntry* e = (LaghuMapEntry*)laghu_xmalloc(sizeof(LaghuMapEntry));
    e->ref = 1; e->key = laghu_str_new(key); e->value = value;
    e->svalue = svalue ? laghu_str_new(svalue) : NULL;
    e->hash = hash;
    g_laghu_map_entry_live++; g_alloc_rec++;
    return e;
}
static LaghuMapEntry* laghu_map_entry_retain(LaghuMapEntry* e) { if (e) e->ref++; return e; }
static void laghu_map_entry_release(LaghuMapEntry* e) {
    if (e && --e->ref == 0) {
        laghu_str_release(e->key); laghu_str_release(e->svalue);
        free(e); g_laghu_map_entry_live--; g_free_rec++;
    }
}
static int laghu_map_entry_equal(LaghuMapEntry* a, LaghuMapEntry* b) {
    if (a == b) return 1;
    if (!a || !b) return 0;
    return laghu_str_equal(a->key, b->key) && a->value == b->value
        && laghu_str_equal(a->svalue, b->svalue);
}
LAGHU_PV_DEFINE(LaghuPVMapEntry, LaghuMapEntry*, laghu_map_entry_retain, laghu_map_entry_release, laghu_map_entry_equal)
"#);
    }
    if gen.has_maps() || gen.has_sets() {
        // Shared hashed index cache (0.28.2): open addressing with
        // double hashing over the persistent-vector entries, for
        // Map get/set and Set contains/add/remove. The vector stays
        // the storage (snapshot sharing, insertion order and
        // serialization unchanged); the index is a cache keyed by
        // retained root identity + length + kind, holding up to 4
        // roots LRU, so alternating between snapshots or between a
        // map and a set does not rebuild. Load factor is capped at
        // 0.5: a build sizes cap >= 2*len, and an append that would
        // pass 0.5 evicts the entry so the next lookup rebuilds at
        // double size (amortized O(1) per append). First lookup on
        // a root builds in O(n); append/update keep the entry
        // current; remove invalidates only that root's entry.
        // Index memory is 4 bytes per slot, transient cache only.
        // Probes and builds are counted per kind for Lab verdicts.
        let has_pv_str = elems.iter().any(|e| e == "String");
        let has_pv_int = elems.iter().any(|e| e == "Int");
        out.push_str(r#"
static long long g_map_hash_probes = 0;
static long long g_map_hash_builds = 0;
static long long g_set_hash_probes = 0;
static long long g_set_hash_builds = 0;
static unsigned long long laghu_hash_mix(unsigned long long h) {
    h ^= h >> 30; h *= 0xbf58476d1ce4e5b9ULL;
    h ^= h >> 27; h *= 0x94d049bb133111ebULL;
    h ^= h >> 31; return h;
}
static unsigned long long laghu_hash_str(const char* s) {
    unsigned long long h = 1469598103934665603ULL;
    for (const unsigned char* p = (const unsigned char*)(s ? s : ""); *p; p++) {
        h ^= *p; h *= 1099511628211ULL;
    }
    return laghu_hash_mix(h);
}
static unsigned long long laghu_hash_int(long long v) {
    return laghu_hash_mix((unsigned long long)v + 0x9e3779b97f4a7c15ULL);
}
/* kind: 0 = Map entry, 1 = Set<String>, 2 = Set<Int> */
typedef struct {
    void* root; int len; int cap; int kind; int* slots; long long stamp;
} LaghuHashIdx;
static LaghuHashIdx g_hash_idx[4];
static long long g_hash_idx_clock = 0;
"#);
        // Root retain/release + element hash/equal, per kind present.
        out.push_str("static void laghu_idx_root_retain(int kind, void* root) {\n");
        if gen.has_maps() {
            out.push_str("    if (kind == 0) { LaghuPVMapEntry_node_retain((LaghuPVMapEntryNode*)root); return; }\n");
        }
        if has_pv_str {
            out.push_str("    if (kind == 1) { LaghuPVStr_node_retain((LaghuPVStrNode*)root); return; }\n");
        }
        if has_pv_int {
            out.push_str("    if (kind == 2) { LaghuPVInt_node_retain((LaghuPVIntNode*)root); return; }\n");
        }
        out.push_str("    (void)kind; (void)root;\n}\n");
        out.push_str("static void laghu_idx_root_release(int kind, void* root) {\n");
        if gen.has_maps() {
            out.push_str("    if (kind == 0) { LaghuPVMapEntry_node_release((LaghuPVMapEntryNode*)root); return; }\n");
        }
        if has_pv_str {
            out.push_str("    if (kind == 1) { LaghuPVStr_node_release((LaghuPVStrNode*)root); return; }\n");
        }
        if has_pv_int {
            out.push_str("    if (kind == 2) { LaghuPVInt_node_release((LaghuPVIntNode*)root); return; }\n");
        }
        out.push_str("    (void)kind; (void)root;\n}\n");
        out.push_str("static unsigned long long laghu_idx_elem_hash(int kind, void* pv, int i) {\n");
        if gen.has_maps() {
            out.push_str("    if (kind == 0) return LaghuPVMapEntry_get((LaghuPVMapEntry*)pv, i)->hash;\n");
        }
        if has_pv_str {
            out.push_str("    if (kind == 1) return laghu_hash_str(laghu_str_cstr(LaghuPVStr_get((LaghuPVStr*)pv, i)));\n");
        }
        if has_pv_int {
            out.push_str("    if (kind == 2) return laghu_hash_int(LaghuPVInt_get((LaghuPVInt*)pv, i));\n");
        }
        out.push_str("    (void)kind; (void)pv; (void)i; return 0;\n}\n");
        out.push_str("static int laghu_idx_elem_equal(int kind, void* pv, int i, const char* key, long long ival, unsigned long long hash) {\n");
        if gen.has_maps() {
            out.push_str("    if (kind == 0) { LaghuMapEntry* e = LaghuPVMapEntry_get((LaghuPVMapEntry*)pv, i); return e && e->hash == hash && !strcmp(laghu_str_cstr(e->key), key ? key : \"\"); }\n");
        }
        if has_pv_str {
            out.push_str("    if (kind == 1) return !strcmp(laghu_str_cstr(LaghuPVStr_get((LaghuPVStr*)pv, i)), key ? key : \"\");\n");
        }
        if has_pv_int {
            out.push_str("    if (kind == 2) return LaghuPVInt_get((LaghuPVInt*)pv, i) == ival;\n");
        }
        out.push_str("    (void)kind; (void)pv; (void)i; (void)key; (void)ival; (void)hash; return 0;\n}\n");
        out.push_str(r#"
static void laghu_idx_slot_insert(LaghuHashIdx* ix, unsigned long long h, int idx) {
    int mask = ix->cap - 1;
    int slot = (int)(h & (unsigned long long)mask);
    int step = (int)(((h >> 32) & (unsigned long long)mask) | 1ULL);
    while (ix->slots[slot]) slot = (slot + step) & mask;
    ix->slots[slot] = idx + 1;
}
static void laghu_idx_evict(LaghuHashIdx* ix) {
    if (ix->root) laghu_idx_root_release(ix->kind, ix->root);
    free(ix->slots); memset(ix, 0, sizeof(*ix));
}
static void laghu_hash_idx_clear_all(void) {
    for (int i = 0; i < 4; i++) laghu_idx_evict(&g_hash_idx[i]);
}
static LaghuHashIdx* laghu_idx_ensure(int kind, void* pv, void* root, int len) {
    LaghuHashIdx* lru = &g_hash_idx[0];
    for (int i = 0; i < 4; i++) {
        LaghuHashIdx* ix = &g_hash_idx[i];
        if (ix->root == root && ix->len == len && ix->kind == kind) {
            ix->stamp = ++g_hash_idx_clock; return ix;
        }
        if (ix->stamp < lru->stamp) lru = ix;
    }
    laghu_idx_evict(lru);
    int cap = 16;
    while (cap < len * 2) cap *= 2; /* load factor <= 0.5 */
    lru->slots = (int*)laghu_xcalloc((size_t)cap, sizeof(int));
    lru->cap = cap; lru->kind = kind; lru->len = len;
    for (int i = 0; i < len; i++)
        laghu_idx_slot_insert(lru, laghu_idx_elem_hash(kind, pv, i), i);
    laghu_idx_root_retain(kind, root);
    lru->root = root; lru->stamp = ++g_hash_idx_clock;
    if (kind == 0) g_map_hash_builds++; else g_set_hash_builds++;
    return lru;
}
static int laghu_idx_lookup(int kind, void* pv, void* root, int len,
                            const char* key, long long ival, unsigned long long h) {
    if (!root || len == 0) return -1;
    LaghuHashIdx* ix = laghu_idx_ensure(kind, pv, root, len);
    int mask = ix->cap - 1;
    int slot = (int)(h & (unsigned long long)mask);
    int step = (int)(((h >> 32) & (unsigned long long)mask) | 1ULL);
    for (;;) {
        if (kind == 0) g_map_hash_probes++; else g_set_hash_probes++;
        int v = ix->slots[slot];
        if (!v) return -1;
        if (laghu_idx_elem_equal(kind, pv, v - 1, key, ival, h)) return v - 1;
        slot = (slot + step) & mask;
    }
}
static LaghuHashIdx* laghu_idx_find_entry(int kind, void* root) {
    if (!root) return NULL;
    for (int i = 0; i < 4; i++)
        if (g_hash_idx[i].root == root && g_hash_idx[i].kind == kind)
            return &g_hash_idx[i];
    return NULL;
}
static int laghu_idx_cached_cap(int kind, void* root) {
    LaghuHashIdx* ix = laghu_idx_find_entry(kind, root);
    return ix ? ix->cap : 0;
}
static void laghu_idx_after_append(int kind, void* old_root, void* new_root,
                                   int new_len, unsigned long long h) {
    LaghuHashIdx* ix = laghu_idx_find_entry(kind, old_root);
    if (!ix) return;
    if (new_len * 2 > ix->cap) { laghu_idx_evict(ix); return; }
    laghu_idx_slot_insert(ix, h, new_len - 1);
    laghu_idx_root_retain(kind, new_root);
    laghu_idx_root_release(kind, ix->root);
    ix->root = new_root; ix->len = new_len; ix->stamp = ++g_hash_idx_clock;
}
static void laghu_idx_after_update(int kind, void* old_root, void* new_root, int len) {
    LaghuHashIdx* ix = laghu_idx_find_entry(kind, old_root);
    if (!ix) return;
    laghu_idx_root_retain(kind, new_root);
    laghu_idx_root_release(kind, ix->root);
    ix->root = new_root; ix->len = len; ix->stamp = ++g_hash_idx_clock;
}
static void laghu_idx_invalidate(int kind, void* root) {
    LaghuHashIdx* ix = laghu_idx_find_entry(kind, root);
    if (ix) laghu_idx_evict(ix);
}
"#);
    }
    if gen.has_maps() {
        out.push_str(r#"
static int laghu_map_set_int(LaghuPVMapEntry* pv, const char* key, long long value) {
    unsigned long long h = laghu_hash_str(key);
    int idx = laghu_idx_lookup(0, pv, pv->root, pv->len, key, 0, h);
    void* old_root = pv->root;
    LaghuMapEntry* e = laghu_map_entry_new(key, value, NULL, h);
    if (idx >= 0) {
        LaghuPVMapEntry_set(pv, idx, e);
        laghu_idx_after_update(0, old_root, pv->root, pv->len);
    } else {
        LaghuPVMapEntry_append(pv, e);
        laghu_idx_after_append(0, old_root, pv->root, pv->len, h);
    }
    return pv->len;
}
static int laghu_map_set_str(LaghuPVMapEntry* pv, const char* key, const char* value) {
    unsigned long long h = laghu_hash_str(key);
    int idx = laghu_idx_lookup(0, pv, pv->root, pv->len, key, 0, h);
    void* old_root = pv->root;
    LaghuMapEntry* e = laghu_map_entry_new(key, 0, value ? value : "", h);
    if (idx >= 0) {
        LaghuPVMapEntry_set(pv, idx, e);
        laghu_idx_after_update(0, old_root, pv->root, pv->len);
    } else {
        LaghuPVMapEntry_append(pv, e);
        laghu_idx_after_append(0, old_root, pv->root, pv->len, h);
    }
    return pv->len;
}
static long long laghu_map_get_int(LaghuPVMapEntry* pv, const char* key) {
    int idx = laghu_idx_lookup(0, pv, pv->root, pv->len, key, 0, laghu_hash_str(key));
    if (idx < 0) { g_map_missing_gets++; return 0; }
    return LaghuPVMapEntry_get(pv, idx)->value;
}
static const char* laghu_map_get_str(LaghuPVMapEntry* pv, const char* key) {
    int idx = laghu_idx_lookup(0, pv, pv->root, pv->len, key, 0, laghu_hash_str(key));
    if (idx < 0) { g_map_missing_gets++; return ""; }
    return laghu_str_cstr(LaghuPVMapEntry_get(pv, idx)->svalue);
}
static int laghu_map_remove(LaghuPVMapEntry* pv, const char* key) {
    int idx = laghu_idx_lookup(0, pv, pv->root, pv->len, key, 0, laghu_hash_str(key));
    if (idx < 0) { g_map_missing_removes++; return pv->len; }
    void* old_root = pv->root;
    LaghuPVMapEntry_remove(pv, idx);
    laghu_idx_invalidate(0, old_root); /* indices shift; next lookup rebuilds this root */
    return pv->len;
}
"#);
    }
    if gen.has_sets() {
        // Set<T> runtime: elements in the same persistent vector as
        // lists, so snapshot sharing, insertion order and
        // serialization are the list machinery. add() dedups through
        // the hashed index (duplicate add is a counted no-op, root
        // untouched), contains() is a hashed lookup (0.28.2, was a
        // linear scan), remove() of a missing element is a counted
        // no-op.
        out.push_str(r#"
static long long g_set_dup_adds = 0;
static long long g_set_missing_removes = 0;
"#);
        if elems.iter().any(|e| e == "String") {
            out.push_str(r#"
static int laghu_set_contains_str(LaghuPVStr* pv, const char* v) {
    return laghu_idx_lookup(1, pv, pv->root, pv->len, v, 0, laghu_hash_str(v)) >= 0;
}
static int laghu_set_add_str(LaghuPVStr* pv, const char* v) {
    unsigned long long h = laghu_hash_str(v);
    if (laghu_idx_lookup(1, pv, pv->root, pv->len, v, 0, h) >= 0) {
        g_set_dup_adds++; return pv->len;
    }
    void* old_root = pv->root;
    LaghuPVStr_append(pv, laghu_str_new(v ? v : ""));
    laghu_idx_after_append(1, old_root, pv->root, pv->len, h);
    return pv->len;
}
static int laghu_set_remove_str(LaghuPVStr* pv, const char* v) {
    int idx = laghu_idx_lookup(1, pv, pv->root, pv->len, v, 0, laghu_hash_str(v));
    if (idx < 0) { g_set_missing_removes++; return pv->len; }
    void* old_root = pv->root;
    LaghuPVStr_remove(pv, idx);
    laghu_idx_invalidate(1, old_root);
    return pv->len;
}
"#);
        }
        if elems.iter().any(|e| e == "Int") {
            out.push_str(r#"
static int laghu_set_contains_int(LaghuPVInt* pv, long long v) {
    return laghu_idx_lookup(2, pv, pv->root, pv->len, NULL, v, laghu_hash_int(v)) >= 0;
}
static int laghu_set_add_int(LaghuPVInt* pv, long long v) {
    unsigned long long h = laghu_hash_int(v);
    if (laghu_idx_lookup(2, pv, pv->root, pv->len, NULL, v, h) >= 0) {
        g_set_dup_adds++; return pv->len;
    }
    void* old_root = pv->root;
    LaghuPVInt_append(pv, v);
    laghu_idx_after_append(2, old_root, pv->root, pv->len, h);
    return pv->len;
}
static int laghu_set_remove_int(LaghuPVInt* pv, long long v) {
    int idx = laghu_idx_lookup(2, pv, pv->root, pv->len, NULL, v, laghu_hash_int(v));
    if (idx < 0) { g_set_missing_removes++; return pv->len; }
    void* old_root = pv->root;
    LaghuPVInt_remove(pv, idx);
    laghu_idx_invalidate(2, old_root);
    return pv->len;
}
"#);
        }
    }
    out.push('\n');
    out
}

// Lab Map verdict (0.24.0): operates on the first Map state field.
// Proves, from measured values: set/get/update/remove/count on a
// local persistent vector, snapshot retained before set unchanged
// after set (structural sharing: shared trie nodes counted), and a
// serialize/restore round-trip of the whole state with the map
// populated. The field's prior contents are restored afterwards.
pub(crate) fn lab_map_c(gen: &Gen) -> String {
    let Some((field, _key, val)) = gen.first_map_field() else {
        return "static const char* laghu_builtin_labMapVerdict(void) { return \"FAIL no Map state field\"; }\n".into();
    };
    let is_str = val == "String";
    let set_a = if is_str { "laghu_map_set_str(&local, \"alpha\", \"one\")" } else { "laghu_map_set_int(&local, \"alpha\", 1)" };
    let set_b = if is_str { "laghu_map_set_str(&local, \"beta\", \"two\")" } else { "laghu_map_set_int(&local, \"beta\", 2)" };
    let set_a2 = if is_str { "laghu_map_set_str(&local, \"alpha\", \"uno\")" } else { "laghu_map_set_int(&local, \"alpha\", 10)" };
    let get_a = if is_str { "!strcmp(laghu_map_get_str(&local, \"alpha\"), \"uno\")" } else { "laghu_map_get_int(&local, \"alpha\") == 10" };
    let snap_a = if is_str { "!strcmp(laghu_map_get_str(&snap, \"alpha\"), \"one\")" } else { "laghu_map_get_int(&snap, \"alpha\") == 1" };
    let snap_b_missing = if is_str { "laghu_map_get_str(&snap, \"beta\")[0] == 0" } else { "laghu_map_get_int(&snap, \"beta\") == 0" };
    format!(r#"
static const char* laghu_builtin_labMapVerdict(void) {{
    static char r[1536];
    LaghuPVMapEntry local; memset(&local, 0, sizeof(local));
    {set_a};
    LaghuPVMapEntry snap = local; LaghuPVMapEntry_retain(&snap);
    {set_b};
    {set_a2};
    int count_after_sets = local.len;
    int get_ok = {get_a};
    int snap_ok = snap.len == 1 && {snap_a} && {snap_b_missing};
    int shared = LaghuPVMapEntry_shared_count(snap.root, local.root);
    int snap_nodes = LaghuPVMapEntry_node_count(snap.root);
    laghu_map_remove(&local, "beta");
    int count_after_remove = local.len;
    long long missing_before = g_map_missing_removes;
    laghu_map_remove(&local, "never-present");
    int missing_remove_noop = local.len == count_after_remove
        && g_map_missing_removes == missing_before + 1;
    LaghuPVMapEntry_release(&snap);
    LaghuPVMapEntry_release(&local);
    /* Bulk sharing: 40 entries span two leaves; snapshot, then set
       one existing key — the untouched leaf must be shared by node
       identity and the snapshot value unchanged. */
    LaghuPVMapEntry bulk; memset(&bulk, 0, sizeof(bulk));
    for (int i = 0; i < 40; i++) {{
        char k[32]; snprintf(k, sizeof(k), "key%d", i);
        {bulk_pop};
    }}
    LaghuPVMapEntry bsnap = bulk; LaghuPVMapEntry_retain(&bsnap);
    {bulk_set};
    int bulk_shared = LaghuPVMapEntry_shared_count(bsnap.root, bulk.root);
    int bulk_nodes = LaghuPVMapEntry_node_count(bsnap.root);
    int bulk_snap_ok = bsnap.len == 40 && {bulk_snap_get};
    /* Alternating snapshot/local gets (0.28.2): both roots stay in
       the 4-root index cache, so no rebuilds during the loop. */
    long long alt_builds_before = g_map_hash_builds;
    int alt_ok = 1;
    for (int i = 0; i < 100; i++) {{
        if (!({bulk_snap_get})) alt_ok = 0;
        if (!({bulk_get})) alt_ok = 0;
    }}
    long long alt_builds = g_map_hash_builds - alt_builds_before;
    LaghuPVMapEntry_release(&bsnap);
    LaghuPVMapEntry_release(&bulk);
    /* Hashed lookup at scale: 10000 entries, then 10000 gets and
       100 missing gets. Probes counted inside the index lookup;
       a linear scan would average about 5000 probes per get.
       0.28.2 tuning: load factor capped at 0.5 (cap 32768 here)
       plus double hashing, against 2.01 probes/get at load 0.61
       with linear probing in 0.27.0. */
    LaghuPVMapEntry big; memset(&big, 0, sizeof(big));
    long long expected = 0;
    double set_t0 = laghu_now_ms();
    for (int i = 0; i < 10000; i++) {{
        char k[32]; snprintf(k, sizeof(k), "key%d", i);
        {big_set};
        expected += {big_expected};
    }}
    double set_ms = laghu_now_ms() - set_t0;
    long long probes_before = g_map_hash_probes;
    long long builds_before = g_map_hash_builds;
    long long checksum = 0;
    double get_t0 = laghu_now_ms();
    for (int i = 0; i < 10000; i++) {{
        char k[32]; snprintf(k, sizeof(k), "key%d", i);
        checksum += {big_get};
    }}
    int missing_hits = 0;
    for (int i = 0; i < 100; i++) {{
        char k[32]; snprintf(k, sizeof(k), "absent%d", i);
        if ({big_missing}) missing_hits++;
    }}
    double get_ms = laghu_now_ms() - get_t0;
    long long probes = g_map_hash_probes - probes_before;
    long long builds = g_map_hash_builds - builds_before;
    int index_cap = laghu_idx_cached_cap(0, big.root);
    int big_ok = big.len == 10000 && checksum == expected && missing_hits == 0
        && probes < 10100 * 2 && builds == 0 && index_cap >= 20000;
    LaghuPVMapEntry_release(&big);
    laghu_hash_idx_clear_all();
    /* Round-trip: populate the real field, serialize, defaults,
       restore, and compare the whole-state hash. */
    char* before = laghu_serialize_alloc(NULL);
    LaghuPVMapEntry_release(&g_state.{field});
    memset(&g_state.{field}, 0, sizeof(g_state.{field}));
    for (int i = 0; i < 40; i++) {{
        char k[32]; snprintf(k, sizeof(k), "key%d", i);
        {pop};
    }}
    unsigned long long h0 = laghu_state_hash();
    char* saved = laghu_serialize_alloc(NULL);
    laghu_defaults();
    laghu_restore_from(saved);
    free(saved);
    unsigned long long h1 = laghu_state_hash();
    int rt_count = g_state.{field}.len;
    int pass = count_after_sets == 2 && get_ok && snap_ok
        && count_after_remove == 1 && missing_remove_noop
        && bulk_snap_ok && bulk_shared > 0 && big_ok
        && alt_ok && alt_builds == 0
        && h0 == h1 && rt_count == 40;
    snprintf(r, sizeof(r),
        "%s map field={field} setGetUpdate=%s countAfterSets=%d snapshotUnchanged=%s sharedNodes=%d/%d bulkSharedNodes=%d/%d bulkSnapshotUnchanged=%s removeCount=%d missingRemoveNoop=%s roundTripHash=%s roundTripCount=%d hashedEntries=10000 setMs=%.3f getMs=%.3f gets=10100 probes=%lld probesPerGetX100=%lld hashBuildsDuringGets=%lld checksum=%lld get=hashed-open-addressing-double-hashing indexCap=%d indexBytes=%d loadX100=%d indexCache=4-root-lru alternatingBuilds=%lld keyHash=cached-in-entry internedKeys=no-labelled missingKey=%s",
        pass ? "PASS" : "FAIL", get_ok ? "ok" : "BAD", count_after_sets,
        snap_ok ? "yes" : "NO", shared, snap_nodes, bulk_shared, bulk_nodes,
        bulk_snap_ok ? "yes" : "NO", count_after_remove,
        missing_remove_noop ? "yes" : "NO", h0 == h1 ? "match" : "MISMATCH",
        rt_count, set_ms, get_ms, probes, probes * 100 / 10100, builds,
        checksum, index_cap, index_cap * 4,
        index_cap ? 10000 * 100 / index_cap : 0, alt_builds, {missing});
    laghu_restore_from(before);
    free(before);
    laghu_hash_idx_clear_all();
    return r;
}}
"#, pop = if is_str { "laghu_map_set_str(&g_state.".to_string() + &field + ", k, k)" }
        else { "laghu_map_set_int(&g_state.".to_string() + &field + ", k, i * 3)" },
        bulk_pop = if is_str { "laghu_map_set_str(&bulk, k, k)" }
            else { "laghu_map_set_int(&bulk, k, i * 3)" },
        bulk_set = if is_str { "laghu_map_set_str(&bulk, \"key0\", \"changed\")" }
            else { "laghu_map_set_int(&bulk, \"key0\", 999)" },
        bulk_snap_get = if is_str { "!strcmp(laghu_map_get_str(&bsnap, \"key0\"), \"key0\")" }
            else { "laghu_map_get_int(&bsnap, \"key0\") == 0" },
        bulk_get = if is_str { "!strcmp(laghu_map_get_str(&bulk, \"key0\"), \"changed\")" }
            else { "laghu_map_get_int(&bulk, \"key0\") == 999" },
        big_set = if is_str { "laghu_map_set_str(&big, k, k)" }
            else { "laghu_map_set_int(&big, k, i * 3)" },
        big_expected = if is_str { "(long long)strlen(k)" } else { "(long long)i * 3" },
        big_get = if is_str { "(long long)strlen(laghu_map_get_str(&big, k))" }
            else { "laghu_map_get_int(&big, k)" },
        big_missing = if is_str { "laghu_map_get_str(&big, k)[0] != 0" }
            else { "laghu_map_get_int(&big, k) != 0" },
        missing = if is_str { "\"empty-string\"" } else { "\"zero\"" })
}


// Lab Set verdict: operates on the first Set state field. Proves
// from measured values: 5000 adds through the hashed index (0.28.2;
// 0.27.0 dedup/contains was a linear scan, addMs=81.3 on device),
// 5000 duplicate adds counted as no-ops with the root untouched,
// insertion order kept, contains hits/misses with probe counts,
// snapshot sharing after one more add with alternating
// snapshot/local contains served from the 4-root cache, remove +
// missing-remove no-op, and a serialize/restore round-trip of the
// whole state with the set populated. Prior field contents are
// restored afterwards.
pub(crate) fn lab_set_c(gen: &Gen) -> String {
    let Some((field, elem)) = gen.first_set_field() else {
        return "static const char* laghu_builtin_labSetVerdict(void) { return \"FAIL no Set state field\"; }\n".into();
    };
    let is_str = elem == "String";
    let pv = pv_type(&elem);
    format!(r#"
static const char* laghu_builtin_labSetVerdict(void) {{
    static char r[1536];
    {pv} local; memset(&local, 0, sizeof(local));
    long long add_probes_before = g_set_hash_probes;
    double add_t0 = laghu_now_ms();
    for (int i = 0; i < 5000; i++) {{
        char k[32]; snprintf(k, sizeof(k), "key%d", i);
        {add_local};
    }}
    double add_ms = laghu_now_ms() - add_t0;
    int count_after_adds = local.len;
    int order_ok = {order_check};
    int index_cap = laghu_idx_cached_cap({kind}, local.root);
    void* root_before_dup = local.root;
    long long dup_before = g_set_dup_adds;
    double dup_t0 = laghu_now_ms();
    for (int i = 0; i < 5000; i++) {{
        char k[32]; snprintf(k, sizeof(k), "key%d", i);
        {add_local};
    }}
    double dup_ms = laghu_now_ms() - dup_t0;
    long long add_probes = g_set_hash_probes - add_probes_before;
    int dup_ok = local.len == 5000 && local.root == root_before_dup
        && g_set_dup_adds == dup_before + 5000;
    long long hits = 0;
    long long contains_probes_before = g_set_hash_probes;
    long long contains_builds_before = g_set_hash_builds;
    double contains_t0 = laghu_now_ms();
    for (int i = 0; i < 5000; i++) {{
        char k[32]; snprintf(k, sizeof(k), "key%d", i);
        if ({contains_local}) hits++;
    }}
    int miss_hits = 0;
    for (int i = 0; i < 100; i++) {{
        char k[32]; snprintf(k, sizeof(k), "absent%d", i);
        if ({contains_miss}) miss_hits++;
    }}
    double contains_ms = laghu_now_ms() - contains_t0;
    long long contains_probes = g_set_hash_probes - contains_probes_before;
    long long contains_builds = g_set_hash_builds - contains_builds_before;
    {pv} snap = local; {pv}_retain(&snap);
    {add_extra};
    int shared = {pv}_shared_count(snap.root, local.root);
    int snap_nodes = {pv}_node_count(snap.root);
    int snap_ok = snap.len == 5000 && !{contains_extra_snap} && {contains_extra_local};
    /* Alternating snapshot/local contains: both roots cached. */
    long long alt_builds_before = g_set_hash_builds;
    int alt_ok = 1;
    for (int i = 0; i < 100; i++) {{
        char k[32]; snprintf(k, sizeof(k), "key%d", 0);
        if (!{contains_snap}) alt_ok = 0;
        if (!{contains_local}) alt_ok = 0;
    }}
    long long alt_builds = g_set_hash_builds - alt_builds_before;
    {pv}_release(&snap);
    for (int i = 0; i < 100; i++) {{
        char k[32]; snprintf(k, sizeof(k), "key%d", i);
        {remove_local};
    }}
    int count_after_remove = local.len;
    long long missing_before = g_set_missing_removes;
    {remove_missing};
    int missing_remove_noop = local.len == count_after_remove
        && g_set_missing_removes == missing_before + 1;
    {pv}_release(&local);
    char* before = laghu_serialize_alloc(NULL);
    {pv}_release(&g_state.{field});
    memset(&g_state.{field}, 0, sizeof(g_state.{field}));
    for (int i = 0; i < 5000; i++) {{
        char k[32]; snprintf(k, sizeof(k), "key%d", i);
        {add_field};
    }}
    unsigned long long h0 = laghu_state_hash();
    char* saved = laghu_serialize_alloc(NULL);
    laghu_defaults();
    laghu_restore_from(saved);
    free(saved);
    unsigned long long h1 = laghu_state_hash();
    int rt_count = g_state.{field}.len;
    int pass = count_after_adds == 5000 && dup_ok && hits == 5000
        && miss_hits == 0 && snap_ok && shared > 0 && order_ok
        && contains_probes < 5100 * 2 && contains_builds == 0
        && alt_ok && alt_builds == 0 && index_cap >= 10000
        && count_after_remove == 4901 && missing_remove_noop
        && h0 == h1 && rt_count == 5000;
    snprintf(r, sizeof(r),
        "%s set field={field} elem={elem} adds=5000 addMs=%.3f dupMs=%.3f countAfterAdds=%d dupAdds=5000 dupNoopRootUnchanged=%s insertionOrder=%s containsHits=%lld containsMissHits=%d containsMs=%.3f contains=hashed-open-addressing-double-hashing addProbes=%lld containsProbes=%lld probesPerContainsX100=%lld hashBuildsDuringContains=%lld indexCap=%d indexBytes=%d loadX100=%d indexCache=4-root-lru alternatingBuilds=%lld snapshotUnchanged=%s sharedNodes=%d/%d removeCount=%d missingRemoveNoop=%s roundTripHash=%s roundTripCount=%d",
        pass ? "PASS" : "FAIL", add_ms, dup_ms, count_after_adds,
        dup_ok ? "yes" : "NO", order_ok ? "kept" : "LOST", hits, miss_hits, contains_ms,
        add_probes, contains_probes, contains_probes * 100 / 5100,
        contains_builds, index_cap, index_cap * 4,
        index_cap ? 5000 * 100 / index_cap : 0, alt_builds,
        snap_ok ? "yes" : "NO", shared, snap_nodes, count_after_remove,
        missing_remove_noop ? "yes" : "NO", h0 == h1 ? "match" : "MISMATCH",
        rt_count);
    laghu_restore_from(before);
    free(before);
    laghu_hash_idx_clear_all();
    return r;
}}
"#, pv = pv, field = field, elem = elem, kind = if is_str { 1 } else { 2 },
        order_check = if is_str {
            "!strcmp(laghu_str_cstr(LaghuPVStr_get(&local, 0)), \"key0\") && !strcmp(laghu_str_cstr(LaghuPVStr_get(&local, 4999)), \"key4999\")"
        } else {
            "LaghuPVInt_get(&local, 0) == 0 && LaghuPVInt_get(&local, 4999) == 4999"
        },
        contains_snap = if is_str { "laghu_set_contains_str(&snap, k)" }
            else { "laghu_set_contains_int(&snap, i)" },
        add_local = if is_str { "laghu_set_add_str(&local, k)" } else { "laghu_set_add_int(&local, i)" },
        contains_local = if is_str { "laghu_set_contains_str(&local, k)" } else { "laghu_set_contains_int(&local, i)" },
        contains_miss = if is_str { "laghu_set_contains_str(&local, k)" } else { "laghu_set_contains_int(&local, 900000 + i)" },
        add_extra = if is_str { "laghu_set_add_str(&local, \"extra\")" } else { "laghu_set_add_int(&local, 999999)" },
        contains_extra_snap = if is_str { "laghu_set_contains_str(&snap, \"extra\")" } else { "laghu_set_contains_int(&snap, 999999)" },
        contains_extra_local = if is_str { "laghu_set_contains_str(&local, \"extra\")" } else { "laghu_set_contains_int(&local, 999999)" },
        remove_local = if is_str { "laghu_set_remove_str(&local, k)" } else { "laghu_set_remove_int(&local, i)" },
        remove_missing = if is_str { "laghu_set_remove_str(&local, \"never-present\")" } else { "laghu_set_remove_int(&local, 424242)" },
        add_field = if is_str { format!("laghu_set_add_str(&g_state.{}, k)", field) }
            else { format!("laghu_set_add_int(&g_state.{}, i)", field) })
}

// Lab State section intrinsics (0.6.0). Operate on the first
// List<Record> state field whose record has id:Int, title:String,
// value:Int (checker E1403) — the Appendix A.1 workload item shape.
pub(crate) fn lab_state_c(gen: &Gen) -> String {
    let Some((field, rec)) = gen.lab_items_field() else {
        return r#"
static const char* laghu_builtin_labStateRoundTrip(long long n) { (void)n; return "FAIL no List<Record> state field"; }
static const char* laghu_builtin_labStateGate(void) { return "FAIL no List<Record> state field"; }
static const char* laghu_builtin_labStateSharing(void) { return "FAIL no List<Record> state field"; }
static const char* laghu_builtin_labStateReplay(void) { return "FAIL no List<Record> state field"; }
static const char* laghu_builtin_labStateSchemaReset(void) { return "FAIL no List<Record> state field"; }
static const char* laghu_builtin_labEnsureItems(long long n) { (void)n; return "FAIL no List<Record> state field"; }
static const char* laghu_builtin_labCollections(void) { return "FAIL no List<Record> state field"; }
static const char* laghu_builtin_labCollectionsSharing(void) { return "FAIL no List<Record> state field"; }
static const char* laghu_builtin_labSoaStored(void) { return "FAIL no List<Record> state field"; }
"#.into();
    };
    let pv = pv_type(&rec);
    let rf = rec_fn(&rec);
    let cmp_value = cmp_name(&rec, "value");
    format!(r#"
// --- Lab State tests on state.{field}: List<{rec}> ---
static {pv} laghu_lab_make_items(int n) {{
    {rec}** items = ({rec}**)laghu_xmalloc(sizeof({rec}*) * (size_t)(n > 0 ? n : 1));
    for (int i = 0; i < n; i++) {{
        char title[64];
        snprintf(title, sizeof(title), "Item %d weather station alpha", i);
        items[i] = {rf}_new(i, title, (long long)i * 37 % 10000);
    }}
    return {pv}_bulk(items, n);
}}
static unsigned long long laghu_lab_hash({pv}* pv) {{
    unsigned long long h = 1469598103934665603ULL;
    for (int i = 0; i < pv->len; i++) {{
        {rec}* r = {pv}_get(pv, i);
        h ^= (unsigned long long)(r->id + 1000003LL * r->value); h *= 1099511628211ULL;
        for (const char* p = laghu_str_cstr(r->title); *p; p++) {{ h ^= (unsigned char)*p; h *= 1099511628211ULL; }}
    }}
    return h;
}}
// List-test setup (0.7.1): populate state.{field} to at least n items
// in place, so the host list test sets up its own precondition instead
// of reporting PARTIAL. (labStateRoundTrip deliberately does NOT leave
// items in state — it measures a local vector — which made the old
// 'populate first' instruction unreachable.) Returns items + setupMs.
static const char* laghu_builtin_labEnsureItems(long long n_ll) {{
    static char r[256];
    int n = n_ll < 0 ? 0 : (n_ll > 100000 ? 100000 : (int)n_ll);
    double setup_ms = 0;
    if (g_state.{field}.len < n) {{
        double t0 = laghu_now_ms();
        {pv} fresh = laghu_lab_make_items(n);
        {pv}_release(&g_state.{field});
        g_state.{field} = fresh;
        setup_ms = laghu_now_ms() - t0;
    }}
    snprintf(r, sizeof(r), "items=%d setupMs=%.1f stateItemsReplaced=%s", g_state.{field}.len, setup_ms,
        setup_ms > 0 ? "true(list-test setup)" : "false");
    return r;
}}
static const char* laghu_builtin_labClearItems(void) {{
    static char r[256];
    int before = g_state.{field}.len;
    {pv}_release(&g_state.{field});
    g_state.{field}.root = NULL; g_state.{field}.len = 0; g_state.{field}.shift = 0;
    snprintf(r, sizeof(r), "releasedItems=%d retainedItems=0", before);
    return r;
}}
static const char* laghu_builtin_labStateRoundTrip(long long n_ll) {{
    static char r[512];
    int n = n_ll < 0 ? 0 : (n_ll > 100000 ? 100000 : (int)n_ll);
    {pv} pv = laghu_lab_make_items(n);
    unsigned long long h0 = laghu_lab_hash(&pv);
    double t0 = laghu_now_ms();
    LaghuBuf b; laghu_buf_init(&b);
    for (int i = 0; i < pv.len; i++) {{
        {rec}* it = {pv}_get(&pv, i);
        if (i) laghu_buf_putc(&b, '\t');
        laghu_buf_appendf(&b, "%lld\x1f", it->id);
        laghu_buf_append_escaped(&b, laghu_str_cstr(it->title));
        laghu_buf_appendf(&b, "\x1f%lld", it->value);
    }}
    double ser_ms = laghu_now_ms() - t0;
    size_t bytes = b.len;
    t0 = laghu_now_ms();
    {pv} back; back.root = NULL; back.len = 0; back.shift = 0;
    if (b.len > 0) {{
        int count = 1;
        for (size_t i = 0; i < b.len; i++) if (b.buf[i] == '\t') count++;
        {rec}** items = ({rec}**)laghu_xmalloc(sizeof({rec}*) * (size_t)count);
        int idx = 0; char* p = b.buf;
        for (;;) {{
            char* tab = strchr(p, '\t'); if (tab) *tab = 0;
            char* f1 = strchr(p, '\x1f'); char* f2 = f1 ? strchr(f1 + 1, '\x1f') : NULL;
            long long id = strtoll(p, NULL, 10);
            char* title = f1 ? f1 + 1 : (char*)"";
            if (f2) *f2 = 0;
            laghu_unescape_inplace(title);
            long long value = f2 ? strtoll(f2 + 1, NULL, 10) : 0;
            items[idx++] = {rf}_new(id, title, value);
            if (!tab) break;
            p = tab + 1;
        }}
        back = {pv}_bulk(items, idx);
    }}
    double res_ms = laghu_now_ms() - t0;
    unsigned long long h1 = laghu_lab_hash(&back);
    int ok = h0 == h1 && back.len == n;
    snprintf(r, sizeof(r), "%s rt%d bytes=%zu serMs=%.3f resMs=%.3f hash=%s",
        ok ? "PASS" : "FAIL", n, bytes, ser_ms, res_ms, h0 == h1 ? "match" : "MISMATCH");
    laghu_buf_free(&b);
    {pv}_release(&pv);
    {pv}_release(&back);
    return r;
}}
static const char* laghu_builtin_labStateGate(void) {{
    static char r[512];
    /* 0.12.1 run-all interaction fix: the gate workload is a fresh
       canonical local vector, never state.{field}. The old form only
       populated state when len != 10000, so a second run (or run-all
       after the list test) started from already-mutated items and the
       checksum drifted (device: 399817 vs expected 399537). Local
       isolation makes the verdict deterministic in any order and
       leaves the user's state items exactly as they were. */
    int state_items_before = g_state.{field}.len;
    void* state_root_before = (void*)g_state.{field}.root;
    double setup_t0 = laghu_now_ms();
    {pv} work = laghu_lab_make_items(10000);
    double setup_ms = laghu_now_ms() - setup_t0;
    long long checksum = 0;
    long long copied0 = g_pv_copied_nodes;
    double t0 = laghu_now_ms();
    for (int iter = 0; iter < 1000; iter++) {{
        {pv} prev = work;
        {pv}_retain(&prev); /* snapshot: O(1) retain */
        for (int k = 0; k < 100; k++) {{
            int idx = (iter * 100 + k * 97) % 10000;
            {rec}* it = {rf}_clone({pv}_get(&work, idx));
            it->value += 1;
            if (k % 10 == 0) {{
                char title[64];
                snprintf(title, sizeof(title), "Item %lld updated %d", it->id, iter);
                laghu_str_release(it->title);
                it->title = laghu_str_new(title);
            }}
            {pv}_set(&work, idx, it);
        }}
        int changed = {pv}_diff(&prev, &work);
        int start = (iter * 37) % 9900;
        long long y = 0;
        for (int i = start; i < start + 100; i++) {{
            {rec}* it = {pv}_get(&work, i);
            y += 24 + (it->title->len % 5) * 4 + (it->value % 3);
            checksum += y % 7;
        }}
        checksum += changed;
        {pv}_release(&prev);
    }}
    double ms = laghu_now_ms() - t0;
    long long copied = g_pv_copied_nodes - copied0;
    int state_preserved = g_state.{field}.len == state_items_before
        && (void*)g_state.{field}.root == state_root_before;
    int ok = checksum == 399537 && ms < 566.1 && state_preserved;
    snprintf(r, sizeof(r),
        "%s gate10k ms=%.1f vsKotlinHost566.1 checksum=%lld copiedNodes=%lld setupMs=%.1f isolated=true stateItemsPreserved=%d statePreserved=%s (device ms vs host baseline)",
        ok ? "PASS" : "FAIL", ms, checksum, copied, setup_ms,
        g_state.{field}.len, state_preserved ? "true" : "false");
    {pv}_release(&work);
    return r;
}}
static const char* laghu_builtin_labStateSharing(void) {{
    static char r[512];
    /* Isolated canonical local vector (0.12.1): sharing counts must
       not depend on, or replace, whatever state currently holds. */
    int state_items_before = g_state.{field}.len;
    void* state_root_before = (void*)g_state.{field}.root;
    {pv} work = laghu_lab_make_items(10000);
    {pv} snap = work;
    {pv}_retain(&snap);
    unsigned long long h0 = laghu_lab_hash(&snap);
    double t0 = laghu_now_ms();
    for (int i = 0; i < 10000; i++) {{ {pv}_node_retain(snap.root); {pv}_node_release(snap.root); }}
    double retain_ns = (laghu_now_ms() - t0) * 1000000.0 / 10000.0;
    long long copied0 = g_pv_copied_nodes;
    for (int k = 0; k < 100; k++) {{
        int idx = (k * 97) % 10000;
        {rec}* it = {rf}_clone({pv}_get(&work, idx));
        it->value += 1;
        {pv}_set(&work, idx, it);
    }}
    long long copied = g_pv_copied_nodes - copied0;
    int total = {pv}_node_count(work.root);
    int shared = {pv}_shared_count(snap.root, work.root);
    unsigned long long h1 = laghu_lab_hash(&snap);
    int changed = {pv}_diff(&snap, &work);
    int state_preserved = g_state.{field}.len == state_items_before
        && (void*)g_state.{field}.root == state_root_before;
    int ok = h0 == h1 && shared > total / 2 && copied <= 100 * 4 && changed == 100
        && state_preserved;
    snprintf(r, sizeof(r),
        "%s sharing sharedNodes=%d/%d copiedNodes=%lld retainNs=%.1f snapHash=%s changed=%d isolated=true stateItemsPreserved=%d statePreserved=%s",
        ok ? "PASS" : "FAIL", shared, total, copied, retain_ns,
        h0 == h1 ? "unchanged" : "CHANGED", changed,
        g_state.{field}.len, state_preserved ? "true" : "false");
    {pv}_release(&snap);
    {pv}_release(&work);
    return r;
}}
static void laghu_lab_apply_ops({pv}* pv) {{
    for (int k = 0; k < 200; k++) {{
        int idx = (k * 37) % 1000;
        {rec}* it = {rf}_clone({pv}_get(pv, idx));
        it->value += k;
        if (k % 10 == 0) {{
            char title[64];
            snprintf(title, sizeof(title), "Item %lld replayed %d", it->id, k);
            laghu_str_release(it->title);
            it->title = laghu_str_new(title);
        }}
        {pv}_set(pv, idx, it);
    }}
}}
static const char* laghu_builtin_labStateReplay(void) {{
    static char r[512];
    {pv} base = laghu_lab_make_items(1000);
    unsigned long long hbase = laghu_lab_hash(&base);
    {pv} a = base; {pv}_retain(&a);
    laghu_lab_apply_ops(&a);
    {pv} b = base; {pv}_retain(&b);
    laghu_lab_apply_ops(&b); /* replay the same event log */
    unsigned long long ha = laghu_lab_hash(&a);
    unsigned long long hb = laghu_lab_hash(&b);
    unsigned long long hbase2 = laghu_lab_hash(&base);
    int ok = ha == hb && hbase == hbase2;
    snprintf(r, sizeof(r), "%s replay ops=200 items=1000 hash=%s base=%s",
        ok ? "PASS" : "FAIL", ha == hb ? "match" : "MISMATCH",
        hbase == hbase2 ? "unchanged" : "CHANGED");
    {pv}_release(&a);
    {pv}_release(&b);
    {pv}_release(&base);
    return r;
}}
static const char* laghu_builtin_labStateSchemaReset(void) {{
    static char r[768];
    /* Phase 1.1 semantics: a foreign fingerprint WITH a descriptor
       migrates by exact name+type (here the descriptor is this app's
       own, so everything preserves); a legacy foreign save WITHOUT a
       descriptor resets to defaults, labelled. No ensure-10k setup
       (0.12.1): any item count, original bytes restore exactly. */
    int items_before = g_state.{field}.len;
    unsigned long long h0 = laghu_state_hash();
    char* orig = laghu_serialize_alloc(NULL);
    char* tampered = (char*)laghu_xmalloc(strlen(orig) + 1);
    strcpy(tampered, orig);
    char* nl = strchr(tampered, '\n');
    if (nl && nl > tampered) nl[-1] = nl[-1] == '0' ? '1' : '0';
    laghu_restore_from(tampered);
    int preserved_ok = g_state.{field}.len == items_before
        && laghu_state_hash() == h0 && g_mig_mode == 1
        && g_mig_preserved == LAGHU_FIELD_COUNT;
    /* Legacy form: flipped header + value lines, descriptor removed. */
    char* legacy = (char*)laghu_xmalloc(strlen(orig) + 1);
    char* nl1 = strchr(tampered, '\n');
    char* nl2 = nl1 ? strchr(nl1 + 1, '\n') : NULL;
    if (nl1 && nl2) {{
        size_t head = (size_t)(nl1 - tampered) + 1;
        memcpy(legacy, tampered, head);
        strcpy(legacy + head, nl2 + 1);
    }} else {{
        strcpy(legacy, tampered);
    }}
    laghu_restore_from(legacy);
    int defaults_ok = g_state.{field}.len == 0 && g_nav_depth == 1 && g_mig_mode == 3;
    laghu_restore_from(orig);
    unsigned long long h1 = laghu_state_hash();
    int ok = preserved_ok && defaults_ok && h0 == h1
        && g_state.{field}.len == items_before;
    snprintf(r, sizeof(r), "%s schemaReset(simulated) foreignHeaderWithDescriptor->preservedByNameType=%s legacyForeignNoDescriptor->defaults=%s restoredItems=%d statePreserved=%s hash=%s",
        ok ? "PASS" : "FAIL", preserved_ok ? "yes" : "no",
        defaults_ok ? "yes" : "no", g_state.{field}.len,
        g_state.{field}.len == items_before ? "true" : "false",
        h0 == h1 ? "match" : "MISMATCH");
    free(legacy);
    free(tampered);
    free(orig);
    return r;
}}
// --- Lab collections ops (Phase 1.2): remove/insert/sortBy/filter/
// map on an isolated local vector; snapshot retained across every op
// must stay byte-identical, elements/trie subtrees are shared, and
// out-of-range remove/insert are counted no-ops. State is untouched.
static int laghu_lab_keep_big({rec}* it) {{ return it->value >= 5000; }}
static {rec}* laghu_lab_bump({rec}* it) {{
    {rec}* c = {rf}_clone(it); c->value += 100; return c;
}}
static int laghu_lab_shared_ptrs({pv}* snap, {pv}* work) {{
    int shared = 0;
    for (int i = 0; i < work->len; i++) {{
        {rec}* w = {pv}_get(work, i);
        for (int j = 0; j < snap->len; j++)
            if ({pv}_get(snap, j) == w) {{ shared++; break; }}
    }}
    return shared;
}}
static const char* laghu_builtin_labCollections(void) {{
    static char r[896];
    int state_items_before = g_state.{field}.len;
    void* state_root_before = (void*)g_state.{field}.root;
    {pv} work = laghu_lab_make_items(1000);
    {pv} snap = work; {pv}_retain(&snap);
    unsigned long long h0 = laghu_lab_hash(&snap);
    long long sum0 = 0;
    for (int i = 0; i < work.len; i++) sum0 += {pv}_get(&work, i)->value;
    long long copied0 = g_pv_copied_nodes;
    long long oob0 = g_pv_oob_noops;
    int ok = 1;
    /* remove(0): id 0 (value 0) leaves, id 1 becomes first. */
    ok = ok && {pv}_remove(&work, 0) == 1 && work.len == 999
        && {pv}_get(&work, 0)->id == 1;
    /* insert(0, ...): new head, count back to 1000. */
    ok = ok && {pv}_insert(&work, 0, {rf}_new(99999, "inserted", 12345)) == 1
        && work.len == 1000 && {pv}_get(&work, 0)->id == 99999;
    /* sortBy(value): stable ascending, sum preserved. */
    {pv}_sort_cmp(&work, {cmp_value});
    long long sum_sorted = 0; int ascending = 1;
    for (int i = 0; i < work.len; i++) {{
        sum_sorted += {pv}_get(&work, i)->value;
        if (i && {pv}_get(&work, i - 1)->value > {pv}_get(&work, i)->value) ascending = 0;
    }}
    ok = ok && ascending && sum_sorted == sum0 + 12345;
    /* filter(keepBig): expected count/sum computed before filtering. */
    int exp_count = 0; long long exp_sum = 0;
    for (int i = 0; i < work.len; i++) {{
        long long v = {pv}_get(&work, i)->value;
        if (v >= 5000) {{ exp_count++; exp_sum += v; }}
    }}
    {pv}_filter(&work, laghu_lab_keep_big);
    int shared_elements = laghu_lab_shared_ptrs(&snap, &work);
    ok = ok && work.len == exp_count;
    /* map(bump): every value +100, titles shared by clone retain. */
    {pv}_map(&work, laghu_lab_bump);
    long long checksum = 0; int mapped_ok = 1;
    for (int i = 0; i < work.len; i++) {{
        long long v = {pv}_get(&work, i)->value;
        checksum += v;
        if (v < 5100) mapped_ok = 0;
    }}
    long long expected = exp_sum + 100LL * exp_count;
    ok = ok && mapped_ok && checksum == expected;
    /* Out-of-range remove/insert: counted no-ops, length unchanged. */
    int len_before_oob = work.len;
    int oob_remove = {pv}_remove(&work, 999999);
    int oob_insert = {pv}_insert(&work, -1, {rf}_new(7, "oob", 7));
    long long oob = g_pv_oob_noops - oob0;
    ok = ok && oob_remove == 0 && oob_insert == 0 && oob == 2
        && work.len == len_before_oob;
    unsigned long long h1 = laghu_lab_hash(&snap);
    int diff = {pv}_diff(&snap, &work);
    long long copied = g_pv_copied_nodes - copied0;
    int state_preserved = g_state.{field}.len == state_items_before
        && (void*)g_state.{field}.root == state_root_before;
    ok = ok && h0 == h1 && snap.len == 1000 && shared_elements > 0
        && copied > 0 && diff > 0 && diff <= 1000 && state_preserved;
    snprintf(r, sizeof(r),
        "%s collections ops=remove/insert/sortBy(value)/filter(value>=5000)/map(value+100) n=1000->%d checksum=%lld expected=%lld snapHash=%s sharedElements=%d copiedNodes=%lld oobNoops=%lld diff=%d isolated=true statePreserved=%s",
        ok ? "PASS" : "FAIL", work.len, checksum, expected,
        h0 == h1 ? "unchanged" : "CHANGED", shared_elements, copied, oob,
        diff, state_preserved ? "true" : "false");
    {pv}_release(&snap);
    {pv}_release(&work);
    return r;
}}

// Stored SoA verdict (0.21.0): the List<Record> itself is columns.
// Scan reads only the value column arrays in leaves; AoS checksum
// walks materialized rows. Snapshot+set proves structural sharing
// survives columnar leaves; serialize format is unchanged.
static const char* laghu_builtin_labSoaStored(void) {{
    static char r[768];
    {pv} pv = laghu_lab_make_items(10000);
    double t0 = laghu_now_ms();
    long long col_sum = {pv}_scan_value(&pv, 3);
    double col_ms = laghu_now_ms() - t0;
    t0 = laghu_now_ms();
    long long aos_sum = 0;
    for (int i = 0; i < pv.len; i++) {{
        long long v = {pv}_get(&pv, i)->value;
        if (v % 3 == 0) aos_sum += v;
    }}
    double aos_ms = laghu_now_ms() - t0;
    unsigned long long h0 = laghu_lab_hash(&pv);
    {pv} snap = pv; {pv}_retain(&snap);
    {rec}* changed = {rf}_clone({pv}_get(&pv, 5000));
    changed->value = 424242;
    {pv}_set(&pv, 5000, changed);
    int shared = {pv}_shared_count(snap.root, pv.root);
    int total = {pv}_node_count(snap.root);
    int snap_ok = laghu_lab_hash(&snap) == h0;
    long long col_bytes = {pv}_column_bytes(&pv);
    int ok = col_sum == aos_sum && shared > total / 2 && snap_ok;
    snprintf(r, sizeof(r), "%s soaStored layout=soa-columns rows=%d columnBytes=%lld colScanMs=%.3f aosScanMs=%.3f checksum=%lld checksumMatch=%s sharedNodes=%d/%d snapHash=%s serializeFormat=unchanged(row-order,migration-compatible) (leaves are field columns; rows are materialized views)",
        ok ? "PASS" : "FAIL", pv.len, col_bytes, col_ms, aos_ms, col_sum,
        col_sum == aos_sum ? "true" : "false", shared, total,
        snap_ok ? "unchanged" : "CHANGED");
    {pv}_release(&snap);
    {pv}_release(&pv);
    return r;
}}
static const char* laghu_builtin_labCollectionsSharing(void) {{
    static char r[896];
    int state_items_before = g_state.{field}.len;
    void* state_root_before = (void*)g_state.{field}.root;
    {pv} work = laghu_lab_make_items(10000);
    {pv} snap = work; {pv}_retain(&snap);
    unsigned long long h0 = laghu_lab_hash(&snap);
    int total_nodes = {pv}_node_count(snap.root);
    long long copied0 = g_pv_copied_nodes;
    /* remove + insert-back at the middle: aligned prefix/suffix
       subtrees are retained by identity, values return to snapshot. */
    {pv}_remove(&work, 5000);
    int shared_after_remove = {pv}_shared_count(snap.root, work.root);
    {pv}_insert(&work, 5000, {rf}_clone({pv}_get(&snap, 5000)));
    int shared_trie = {pv}_shared_count(snap.root, work.root);
    int diff = {pv}_diff(&snap, &work);
    long long copied = g_pv_copied_nodes - copied0;
    /* filter on a retained copy shares element pointers; map clones
       records but shares their title strings by retain. */
    {pv} work2 = snap; {pv}_retain(&work2);
    {pv}_filter(&work2, laghu_lab_keep_big);
    int shared_elements = laghu_lab_shared_ptrs(&snap, &work2);
    int filtered = work2.len;
    {pv}_map(&work2, laghu_lab_bump);
    int shared_titles = 0;
    for (int i = 0; i < work2.len; i++) {{
        LaghuStr* title = {pv}_get(&work2, i)->title;
        for (int j = 0; j < snap.len; j++)
            if ({pv}_get(&snap, j)->title == title) {{ shared_titles++; break; }}
    }}
    unsigned long long h1 = laghu_lab_hash(&snap);
    int state_preserved = g_state.{field}.len == state_items_before
        && (void*)g_state.{field}.root == state_root_before;
    int ok = h0 == h1 && shared_after_remove > 0 && shared_trie > 0
        && diff == 0 && copied > 0 && shared_elements == filtered
        && shared_titles == filtered && state_preserved;
    snprintf(r, sizeof(r),
        "%s collectionsSharing sharedTrieNodes=%d/%d sharedAfterRemove=%d copiedNodes=%lld diffAfterRemoveInsert=%d sharedElements=%d/%d sharedTitlesAfterMap=%d snapHash=%s isolated=true statePreserved=%s",
        ok ? "PASS" : "FAIL", shared_trie, total_nodes,
        shared_after_remove, copied, diff, shared_elements, filtered,
        shared_titles, h0 == h1 ? "unchanged" : "CHANGED",
        state_preserved ? "true" : "false");
    {pv}_release(&work2);
    {pv}_release(&snap);
    {pv}_release(&work);
    return r;
}}
"#)
}


// Lab schema-migration intrinsics (Phase 1.1). Each constructs a
// simulated old-schema save (foreign fingerprint + descriptor) and
// restores it through the real laghu_restore_from, checks the
// preserved/added/removed/type-changed/nav outcome against probe
// fields (checker E1404 guarantees two String + two Int fields),
// then restores the original state and verifies its hash. Verdicts
// are labelled simulated; the restore path itself is the device path.
pub(crate) fn lab_migration_c(gen: &Gen) -> String {
    let strings: Vec<&Field> = gen.fields.iter().filter(|f| f.ty.name == "String").collect();
    let ints: Vec<&Field> = gen.fields.iter().filter(|f| f.ty.name == "Int").collect();
    if strings.len() < 2 || ints.len() < 2 {
        return r#"
static const char* laghu_builtin_labMigration(void) { return "FAIL no migration probe fields (E1404)"; }
static const char* laghu_builtin_labMigrationType(void) { return "FAIL no migration probe fields (E1404)"; }
static const char* laghu_builtin_labMigrationNav(void) { return "FAIL no migration probe fields (E1404)"; }
"#.into();
    }
    let (s0, s1, i0, i1) = (strings[0], strings[1], ints[0], ints[1]);
    let s1_default = match &s1.default {
        Some(Expr::Str(v)) => strip_templates(v),
        _ => String::new(),
    };
    let i0_default = match &i0.default {
        Some(Expr::Int(v)) => *v,
        _ => 0,
    };
    let foreign = if schema_fingerprint(gen) == "laghustate1:0000000000000000" {
        "laghustate1:0000000000000001"
    } else {
        "laghustate1:0000000000000000"
    };
    let screens_tokens: String = gen.screens.iter()
        .map(|(n, _, _)| format!("\ts:{}", n)).collect();
    let n_screens = gen.screens.len().max(1);
    let (nav_probe, exp_depth, exp_screen) = if n_screens > 1 {
        ("0,1", 2, 1)
    } else {
        ("0", 1, 0)
    };
    let mig_save = format!(
        "{foreign}\nschema2\tf:{}:String\tf:{}:Int\tf:removedProbe:String{screens_tokens}\nmig-preserved\n424242\ngone\nnav:{nav_probe}\n",
        s0.name, i0.name);
    let type_save = format!(
        "{foreign}\nschema2\tf:{}:String\tf:{}:String\tf:{}:Int{screens_tokens}\nmig-preserved\n999\n777\nnav:0\n",
        s0.name, i0.name, i1.name);
    // Nav probe: descriptor screens reversed plus a removed screen, so
    // the nav indices only land correctly if mapped by screen name.
    let reversed_tokens: String = gen.screens.iter().rev()
        .map(|(n, _, _)| format!("\ts:{}", n)).collect();
    let nav_save = if n_screens > 1 {
        format!("{foreign}\nschema2\tf:{}:String{reversed_tokens}\ts:RemovedScreen\nmig-preserved\nnav:{},{},{}\n",
            s0.name, n_screens - 1, n_screens, n_screens - 2)
    } else {
        format!("{foreign}\nschema2\tf:{}:String{reversed_tokens}\ts:RemovedScreen\nmig-preserved\nnav:0,1\n",
            s0.name)
    };
    let cstr = |s: &str| c_escape(s).replace('\t', "\\t").replace('\n', "\\n");
    let (mig_save, type_save, nav_save) = (cstr(&mig_save), cstr(&type_save), cstr(&nav_save));
    let (s0n, s1n, i0n, i1n) = (&s0.name, &s1.name, &i0.name, &i1.name);
    let s1_default_c = c_escape(&s1_default);
    let added_mig = gen.fields.len() - 2;
    let added_type = gen.fields.len() - 3;
    format!(r#"
// --- Lab schema-migration tests (simulated old->new saves, real restore) ---
static const char* laghu_builtin_labMigration(void) {{
    static char r[2048];
    unsigned long long h0 = laghu_state_hash();
    char* orig = laghu_serialize_alloc(NULL);
    laghu_restore_from("{mig_save}");
    int preserved_ok = strcmp(g_state.{s0n}, "mig-preserved") == 0 && g_state.{i0n} == 424242;
    int added_ok = strcmp(g_state.{s1n}, "{s1_default_c}") == 0;
    int nav_ok = g_nav_depth == {exp_depth} && g_nav[g_nav_depth - 1] == {exp_screen};
    int counts_ok = g_mig_preserved == 2 && g_mig_added == {added_mig}
        && g_mig_dropped == 1 && g_mig_type_changed == 0;
    const char* mode = laghu_migration_mode_name();
    int p = g_mig_preserved, a = g_mig_added, d = g_mig_dropped, t = g_mig_type_changed;
    laghu_restore_from(orig);
    unsigned long long h1 = laghu_state_hash();
    int ok = preserved_ok && added_ok && nav_ok && counts_ok && h0 == h1;
    snprintf(r, sizeof(r), "%s migration(simulated old->new) preserved={s0n}:String+{i0n}:Int addedDefault={s1n} removedDropped=removedProbe navPreserved=depth{exp_depth}/screen{exp_screen} mode=%s preservedCount=%d addedCount=%d droppedCount=%d typeChangedCount=%d statePreserved=%s hash=%s",
        ok ? "PASS" : "FAIL", mode, p, a, d, t,
        h0 == h1 ? "true" : "false", h0 == h1 ? "match" : "MISMATCH");
    free(orig);
    return r;
}}
static const char* laghu_builtin_labMigrationType(void) {{
    static char r[2048];
    unsigned long long h0 = laghu_state_hash();
    char* orig = laghu_serialize_alloc(NULL);
    laghu_restore_from("{type_save}");
    int reset_ok = g_state.{i0n} == {i0_default};
    int others_ok = strcmp(g_state.{s0n}, "mig-preserved") == 0
        && g_state.{i1n} == 777
        && strcmp(g_state.{s1n}, "{s1_default_c}") == 0;
    int counts_ok = g_mig_preserved == 2 && g_mig_added == {added_type}
        && g_mig_dropped == 0 && g_mig_type_changed == 1;
    const char* mode = laghu_migration_mode_name();
    int p = g_mig_preserved, a = g_mig_added, d = g_mig_dropped, t = g_mig_type_changed;
    laghu_restore_from(orig);
    unsigned long long h1 = laghu_state_hash();
    int ok = reset_ok && others_ok && counts_ok && h0 == h1;
    snprintf(r, sizeof(r), "%s migrationType(simulated) typeChangedResetOnly={i0n}:Int->String resetToDefault={i0_default} preservedOther={s0n}:String+{i1n}:Int addedDefault={s1n} mode=%s preservedCount=%d addedCount=%d droppedCount=%d typeChangedCount=%d statePreserved=%s hash=%s",
        ok ? "PASS" : "FAIL", mode, p, a, d, t,
        h0 == h1 ? "true" : "false", h0 == h1 ? "match" : "MISMATCH");
    free(orig);
    return r;
}}
static const char* laghu_builtin_labMigrationNav(void) {{
    static char r[2048];
    unsigned long long h0 = laghu_state_hash();
    char* orig = laghu_serialize_alloc(NULL);
    laghu_restore_from("{nav_save}");
    int nav_ok = g_nav_depth == {exp_depth} && g_nav[g_nav_depth - 1] == {exp_screen}
        && g_nav[0] == 0;
    int preserved_ok = strcmp(g_state.{s0n}, "mig-preserved") == 0;
    const char* mode = laghu_migration_mode_name();
    int p = g_mig_preserved, a = g_mig_added, d = g_mig_dropped, t = g_mig_type_changed;
    laghu_restore_from(orig);
    unsigned long long h1 = laghu_state_hash();
    int ok = nav_ok && preserved_ok && h0 == h1;
    snprintf(r, sizeof(r), "%s migrationNav(simulated) navMappedByScreenName=depth{exp_depth}/screen{exp_screen} removedScreenDropped=yes preserved={s0n}:String mode=%s preservedCount=%d addedCount=%d droppedCount=%d typeChangedCount=%d statePreserved=%s hash=%s",
        ok ? "PASS" : "FAIL", mode, p, a, d, t,
        h0 == h1 ? "true" : "false", h0 == h1 ? "match" : "MISMATCH");
    free(orig);
    return r;
}}
"#)
}
