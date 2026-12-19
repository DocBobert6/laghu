/* Collections harness (0.6.0): persistent-vector structural sharing,
   Appendix A.1 gate, round-trips, replay, schema reset, append/index
   language surface, and leak accounting. Includes the generated Lab
   native.c directly so it can reach the static runtime; run under
   ASan/UBSan by tests/run_tests.sh. LAGHU_NATIVE_C is the generated
   native.c path, passed with -D. */
#define _POSIX_C_SOURCE 200809L
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "jni_stub/jni.h"
#include LAGHU_NATIVE_C

static int failures = 0;
static void expect(int cond, const char* what) {
    printf("%s %s\n", cond ? "ok  " : "FAIL", what);
    if (!cond) failures++;
}
static void expect_pass(const char* verdict, const char* what) {
    printf("     %s -> %s\n", what, verdict);
    expect(strncmp(verdict, "PASS", 4) == 0, what);
}

int main(void) {
    laghu_defaults();
    expect(g_state.items.len == 0, "defaults: items empty");

    /* Language surface: append record + CoW field mutation via the
       exposed Laghu function labAppendDemo. */
    laghu_labAppendDemo(&g_state);
    expect(g_state.items.len == 1, "append: len 1");
    LabItem* it = LaghuPVLabItem_get(&g_state.items, 0);
    expect(it && it->id == 99999 && it->value == 42 &&
           strcmp(laghu_str_cstr(it->title), "appended from Laghu") == 0,
           "append+index mutate: id/title/value");

    /* Snapshot isolation: retain, mutate state, snapshot unchanged. */
    LaghuPVLabItem snap = g_state.items;
    LaghuPVLabItem_retain(&snap);
    unsigned long long h0 = laghu_lab_hash(&snap);
    LabItem* clone = laghu_rec_labitem_clone(LaghuPVLabItem_get(&g_state.items, 0));
    clone->value = 1000;
    LaghuPVLabItem_set(&g_state.items, 0, clone);
    expect(laghu_lab_hash(&snap) == h0, "snapshot unchanged after mutation");
    expect(LaghuPVLabItem_get(&snap, 0)->value == 42, "snapshot item value preserved");
    expect(LaghuPVLabItem_diff(&snap, &g_state.items) == 1, "identity diff counts 1");
    LaghuPVLabItem_release(&snap);

    /* Lab State verdicts (measured, self-checking). */
    expect_pass(laghu_builtin_labStateRoundTrip(100), "round-trip 100");
    expect_pass(laghu_builtin_labStateRoundTrip(1000), "round-trip 1000");
    expect_pass(laghu_builtin_labStateRoundTrip(10000), "round-trip 10000");

    /* Run-all interaction regression (0.12.1, device-found): state
       already holds 10000 MUTATED items (as after a prior gate/list
       run). The gate must still produce the canonical checksum —
       twice — and must not touch the retained state. The old gate
       started from these mutated items and reported checksum=399817
       FAIL on device. */
    laghu_builtin_labEnsureItems(10000);
    { LabItem* m = laghu_rec_labitem_clone(LaghuPVLabItem_get(&g_state.items, 0));
      m->value += 12345;
      laghu_str_release(m->title); m->title = laghu_str_new("mutated retained item");
      LaghuPVLabItem_set(&g_state.items, 0, m);
      LabItem* m2 = laghu_rec_labitem_clone(LaghuPVLabItem_get(&g_state.items, 9999));
      m2->value += 777;
      LaghuPVLabItem_set(&g_state.items, 9999, m2); }
    unsigned long long mutated_hash = laghu_lab_hash(&g_state.items);
    expect(g_state.items.len == 10000, "pre-populated: 10k mutated items retained");
#ifdef LAGHU_HARNESS_ASAN
    /* ASan inflates timing ~10x: check checksum/sharing, not the ms gate. */
    { const char* g = laghu_builtin_labStateGate();
      printf("     gate (ASan, timing exempt) -> %s\n", g);
      expect(strstr(g, "checksum=399537") != NULL, "gate checksum under ASan");
      expect(strstr(g, "isolated=true") != NULL, "gate isolated label");
      expect(strstr(g, "statePreserved=true") != NULL, "gate state preserved label"); }
#else
    expect_pass(laghu_builtin_labStateGate(), "Appendix A.1 gate from mutated state");
    expect_pass(laghu_builtin_labStateGate(), "Appendix A.1 gate second run deterministic");
#endif
    expect(g_state.items.len == 10000, "gate preserves retained 10k items");
    expect(laghu_lab_hash(&g_state.items) == mutated_hash,
           "gate leaves retained items byte-identical");
    expect_pass(laghu_builtin_labStateSharing(), "sharing counts from mutated state");
    expect(laghu_lab_hash(&g_state.items) == mutated_hash,
           "sharing leaves retained items byte-identical");
    expect_pass(laghu_builtin_labStateReplay(), "replay");
    expect_pass(laghu_builtin_labStateSchemaReset(), "schema reset (simulated)");
    expect(laghu_lab_hash(&g_state.items) == mutated_hash,
           "schema reset restores retained items exactly");

    /* Whole-state serialize/restore at 10k (process-death shape). */
    size_t bytes = 0;
    char* ser = laghu_serialize_alloc(&bytes);
    unsigned long long hs = laghu_state_hash();
    laghu_defaults();
    expect(g_state.items.len == 0, "defaults after 10k: items released");
    laghu_restore_from(ser);
    free(ser);
    expect(g_state.items.len == 10000, "restore: 10k items back");
    expect(laghu_state_hash() == hs, "restore: state hash match");
    printf("     state serialize bytes=%zu\n", bytes);

    /* List-test self-populate (0.7.1): from empty, ensure fills state
       in place to 10000 with setupMs reported; second call is a no-op
       with setupMs=0.0. (labStateRoundTrip above deliberately leaves
       state untouched, which is why the list test needs this.) */
    laghu_defaults();
    expect(g_state.items.len == 0, "ensure: starts empty");
    { const char* s = laghu_builtin_labEnsureItems(10000);
      printf("     ensure -> %s\n", s);
      expect(strstr(s, "items=10000") != NULL, "ensure: reports items=10000");
      expect(strstr(s, "setupMs=") != NULL, "ensure: reports setupMs"); }
    expect(g_state.items.len == 10000, "ensure: 10k items left in state");
    { const char* s = laghu_builtin_labEnsureItems(10000);
      printf("     ensure again -> %s\n", s);
      expect(strstr(s, "setupMs=0.0") != NULL, "ensure: no-op when already 10k"); }

    /* Schema reset with arbitrary (non-10k) state (0.12.1): verdict
       must not require 10000 restored items or replace state first. */
    laghu_defaults();
    laghu_labAppendDemo(&g_state);
    { const char* v = laghu_builtin_labStateSchemaReset();
      printf("     schemaReset arbitrary -> %s\n", v);
      expect(strncmp(v, "PASS", 4) == 0, "schema reset PASS with 1 retained item");
      expect(strstr(v, "restoredItems=1") != NULL, "schema reset reports restoredItems=1"); }
    expect(g_state.items.len == 1, "schema reset preserves arbitrary state");
    { const char* v = laghu_builtin_labStateSchemaReset();
      expect(strstr(v, "foreignHeaderWithDescriptor->preservedByNameType=yes") != NULL,
             "schema reset: descriptor foreign header preserves by name+type");
      expect(strstr(v, "legacyForeignNoDescriptor->defaults=yes") != NULL,
             "schema reset: legacy foreign no-descriptor defaults"); }

    /* Schema migration verdicts (Phase 1.1): simulated old->new saves
       through the real restore; retained item must survive each. */
    expect_pass(laghu_builtin_labMigration(), "migration added/removed/nav");
    { const char* v = laghu_builtin_labMigration();
      expect(strstr(v, "mode=descriptor-migration") != NULL, "migration mode labelled");
      expect(strstr(v, "removedDropped=removedProbe") != NULL, "migration removed dropped label"); }
    expect_pass(laghu_builtin_labMigrationType(), "migration type-change reset only");
    { const char* v = laghu_builtin_labMigrationType();
      expect(strstr(v, "typeChangedCount=1") != NULL, "migration type count labelled"); }
    expect_pass(laghu_builtin_labMigrationNav(), "migration nav by screen name");
    { const char* v = laghu_builtin_labMigrationNav();
      expect(strstr(v, "removedScreenDropped=yes") != NULL, "migration nav removed screen label"); }
    expect(g_state.items.len == 1, "migration verdicts preserve retained state");

    /* Collections ops verdicts (Phase 1.2): remove/insert/sortBy/
       filter/map on isolated vectors, snapshot hash unchanged,
       shared elements/trie nodes, counted out-of-range no-ops. */
    expect_pass(laghu_builtin_labCollections(), "collections ops");
    { const char* v = laghu_builtin_labCollections();
      expect(strstr(v, "ops=remove/insert/sortBy(value)/filter(value>=5000)/map(value+100)") != NULL,
             "collections ops label");
      expect(strstr(v, "snapHash=unchanged") != NULL, "collections snapshot hash label");
      expect(strstr(v, "oobNoops=2") != NULL, "collections oob no-ops counted");
      expect(strstr(v, "sharedElements=") != NULL && strstr(v, "sharedElements=0 ") == NULL,
             "collections shared elements > 0"); }
    expect_pass(laghu_builtin_labCollectionsSharing(), "collections sharing");
    { const char* v = laghu_builtin_labCollectionsSharing();
      expect(strstr(v, "sharedTrieNodes=") != NULL, "collections sharing trie label");
      expect(strstr(v, "diffAfterRemoveInsert=0") != NULL, "collections diff sane label");
      expect(strstr(v, "snapHash=unchanged") != NULL, "collections sharing snapshot label"); }
    expect(g_state.items.len == 1, "collections verdicts preserve retained state");

    /* Language surface demo (Phase 1.2): every op through Laghu
       syntax on record/int/string lists, exact expected sequences. */
    { long long oob_before = g_pv_oob_noops;
      laghu_labCollectionsDemo(&g_state);
      expect(g_state.items.len == 2, "demo items len 2");
      LabItem* d0 = LaghuPVLabItem_get(&g_state.items, 0);
      LabItem* d1 = LaghuPVLabItem_get(&g_state.items, 1);
      expect(d0 && strcmp(laghu_str_cstr(d0->title), "bravo") == 0 && d0->value == 120,
             "demo items[0] bravo:120");
      expect(d1 && strcmp(laghu_str_cstr(d1->title), "alpha") == 0 && d1->value == 140,
             "demo items[1] alpha:140");
      expect(g_state.scores.len == 2 && LaghuPVInt_get(&g_state.scores, 0) == 40
             && LaghuPVInt_get(&g_state.scores, 1) == 50, "demo scores 40,50");
      expect(g_state.names.len == 2
             && strcmp(laghu_str_cstr(LaghuPVStr_get(&g_state.names, 0)), "alpha!") == 0
             && strcmp(laghu_str_cstr(LaghuPVStr_get(&g_state.names, 1)), "bravo!") == 0,
             "demo names alpha!,bravo!");
      expect(g_pv_oob_noops - oob_before == 2, "demo oob remove/insert counted no-ops");
      /* Snapshot isolation across a Laghu-surface sort: retained
         snapshot hash unchanged, identity diff counts the reorder. */
      LaghuPVLabItem dsnap = g_state.items;
      LaghuPVLabItem_retain(&dsnap);
      unsigned long long dh0 = laghu_lab_hash(&dsnap);
      LaghuPVLabItem_sort_cmp(&g_state.items, laghu_cmp_labitem_title);
      expect(laghu_lab_hash(&dsnap) == dh0, "demo snapshot unchanged after sortBy(title)");
      expect(LaghuPVLabItem_diff(&dsnap, &g_state.items) == 2,
             "demo identity diff counts reorder");
      LaghuPVLabItem_release(&dsnap); }

    /* Report text completeness + content path (0.12.1): the one
       labReportText() string carries every section line, exceeds the
       old 512-byte string cap, and crosses the pending queue escaped
       (newlines as \\n) without truncation for save/copy. */
    laghu_defaults();
    snprintf(g_state.rGate, sizeof(g_state.rGate), "%s", "PASS gate10k checksum=399537");
    snprintf(g_state.rHost, sizeof(g_state.rHost), "%s", "PASS host idleDelta=0");
    { const char* report = laghu_labReportText(&g_state);
      size_t rlen = strlen(report);
      printf("     report bytes=%zu\n", rlen);
      expect(rlen > 512, "report exceeds old 512-byte string cap");
      const char* labels[] = {"Laghu Lab report", "roundTrip:", "death:", "schema:",
        "declarations:", "stateRt:", "gate:", "sharing:", "replay:", "schemaReset:",
        "migration:", "migrationType:", "migrationNav:", "collections:", "collectionsSharing:",
        "frame:", "damage:", "idle5:", "list:", "text:", "effects:", "notify:",
        "batch:", "wakeups:", "energy:", "background:", "bridge:", "config:",
        "shareOut:", "shareIn:", "deepLink:", "safPick:", "safCreate:",
        "permissions:", "lifecycle:", "parallel:", "cancel:", "taskLifecycle:",
        "timeout:", "channel:", "taskUi:", "arena:", "handle:", "alloc:", "leak:",
        "soa:", "ffi:", "jniBatch:", "toolchain:", "gallery:", "library:", "tracker:",
        "genericList:", "map:", "hotReload:",
        "context:", "host:", "saveStatus:", NULL};
      int complete = 1;
      for (int i = 0; labels[i]; i++) if (!strstr(report, labels[i])) complete = 0;
      expect(complete, "report contains every section line");
      expect(strstr(report, "checksum=399537") != NULL, "report carries gate verdict");
      laghu_clear_pending();
      laghu_builtin_saveToDownloads("laghu-lab-report-{timestamp}.txt", "text/plain", report);
      expect(g_pending && strstr(g_pending, "savedownloads\tlaghu-lab-report-{timestamp}.txt\ttext/plain\t") != NULL,
             "save request queued with filename template");
      expect(g_pending && strstr(g_pending, "gate: PASS gate10k checksum=399537\\n") != NULL,
             "pending payload escaped, newlines preserved");
      expect(g_pending_len > rlen, "pending payload not truncated");
      laghu_clear_pending();
      laghu_builtin_createFile("x.txt", "text/plain", "line1\nline2\tcol");
      expect(g_pending && strstr(g_pending, "createfile\tx.txt\ttext/plain\tline1\\nline2\\tcol\n") != NULL,
             "createFile content queued exact");
      laghu_clear_pending(); }

    /* Verdict-line distinctness (0.24.0, device-found): rLayout holds
       multi-line layout text; serialize/restore must not shift later
       fields, so Gallery/Library/Tracker keep their own verdicts and
       never show layout text. List<String> elements with newline/tab/
       backslash round-trip too. */
    laghu_defaults();
    snprintf(g_state.rLayout, sizeof(g_state.rLayout), "%s",
             "layout report (ARM64 generated C; sizes bytes)\nLaghuStr size=48\npvRoot size=16");
    snprintf(g_state.rGallery, sizeof(g_state.rGallery), "%s", "PASS gallery distinct");
    snprintf(g_state.rLibrary, sizeof(g_state.rLibrary), "%s", "PASS library distinct");
    snprintf(g_state.rTracker, sizeof(g_state.rTracker), "%s", "PASS tracker distinct");
    LaghuPVStr_append(&g_state.names, laghu_str_new("a\nb\tc\\d"));
    { char* saved = laghu_serialize_alloc(NULL);
      laghu_defaults();
      laghu_restore_from(saved);
      free(saved); }
    expect(strcmp(g_state.rGallery, "PASS gallery distinct") == 0,
           "verdict distinctness: rGallery survives multi-line rLayout");
    expect(strcmp(g_state.rLibrary, "PASS library distinct") == 0,
           "verdict distinctness: rLibrary survives multi-line rLayout");
    expect(strcmp(g_state.rTracker, "PASS tracker distinct") == 0,
           "verdict distinctness: rTracker survives multi-line rLayout");
    expect(strstr(g_state.rGallery, "layout") == NULL
           && strstr(g_state.rLibrary, "layout") == NULL
           && strstr(g_state.rTracker, "layout") == NULL,
           "verdict distinctness: no layout text in verdict fields");
    expect(strstr(g_state.rLayout, "pvRoot size=16") != NULL,
           "verdict distinctness: rLayout itself round-trips");
    expect(g_state.names.len == 1
           && strcmp(laghu_str_cstr(LaghuPVStr_get(&g_state.names, 0)), "a\nb\tc\\d") == 0,
           "List<String> element newline/tab/backslash round-trips");

    /* Generic List<T> stored usage (0.24.0): @specialize clones over
       the stored persistent vectors, first/count for Int and String. */
    laghu_labGenericListDemo(&g_state);
    expect_pass(g_state.rGenericList, "generic List<T> stored demo");
    expect(laghu_labListFirst_int(g_state.scores) == 40, "generic clone first Int");
    expect(laghu_labListCount_int(g_state.scores) == 2, "generic clone count Int");
    expect(strcmp(laghu_labListFirst_str(g_state.names), "alpha!") == 0,
           "generic clone first String");
    expect(laghu_labListCount_str(g_state.names) == 2, "generic clone count String");

    /* Map<K, V> (0.24.0): Laghu-surface demo + native sharing /
       round-trip verdict, snapshot unchanged on set, missing-key
       semantics, entry leak counter. */
    laghu_labMapDemo(&g_state);
    expect_pass(g_state.rMap, "map demo (surface + sharing + round-trip)");
    expect(g_state.counts.len == 1 && laghu_map_get_int(&g_state.counts, "alpha") == 10,
           "map state after demo: alpha=10 count=1");
    expect(g_state.labels.len == 1
           && strcmp(laghu_map_get_str(&g_state.labels, "greeting"), "hello") == 0,
           "map String values after demo");
    { LaghuPVMapEntry msnap = g_state.counts;
      LaghuPVMapEntry_retain(&msnap);
      laghu_map_set_int(&g_state.counts, "alpha", 99);
      laghu_map_set_int(&g_state.counts, "gamma", 3);
      expect(msnap.len == 1 && laghu_map_get_int(&msnap, "alpha") == 10
             && laghu_map_get_int(&msnap, "gamma") == 0,
             "map snapshot unchanged on set");
      expect(LaghuPVMapEntry_shared_count(msnap.root, g_state.counts.root) >= 0,
             "map shared-node count measurable");
      LaghuPVMapEntry_release(&msnap); }
    expect_pass(laghu_builtin_labMapVerdict(), "labMapVerdict standalone");

    /* Leak accounting: releasing everything returns counters to zero.
       (ASan/LSan also checks; these counters prove refcount balance.) */
    laghu_defaults();
    printf("     live nodes=%lld live items=%lld live strings=%lld copiedNodes=%lld\n",
           g_pv_live_nodes, g_laghu_rec_labitem_live, g_str_live, g_pv_copied_nodes);
    expect(g_pv_live_nodes == 0, "no leaked PV nodes");
    expect(g_laghu_rec_labitem_live == 0, "no leaked record items");
    expect(g_str_live == 0, "no leaked strings");
    expect(g_laghu_map_entry_live == 0, "no leaked map entries");

    if (failures) { printf("COLLECTIONS HARNESS: %d FAILURES\n", failures); return 1; }
    printf("COLLECTIONS HARNESS: ALL PASSED\n");
    return 0;
}
