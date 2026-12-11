import test from "node:test";
import assert from "node:assert/strict";
import {
  compareVersions,
  versionState,
  readFavorites,
  updateFavorites,
  publicationStatus,
  publicationStatusTone,
  publicationDisplayVersion,
  publicationSubtitle,
  publicationReviewFeedback,
  canUnlistPublication,
  isAuthorUnlistedPublication,
  isAdminUnlistedPublication,
  unlistConfirmDescription,
  publicationDescription,
  publicationCandidates,
  publicationReceiptError,
  COMMUNITY_CATEGORIES,
  COMMUNITY_TABS,
} from "./community-model.js";
test('my components leads community navigation',()=>{
  assert.deepEqual(COMMUNITY_TABS.slice(0,2),[['local','我的组件'],['discover','社区广场']]);
});
test("Hachimi collection is a real publication and discovery category", () => {
  assert.deepEqual(COMMUNITY_CATEGORIES[1], ["hachimi", "哈基米专属"]);
  assert.equal(new Set(COMMUNITY_CATEGORIES.map(([id]) => id)).size, COMMUNITY_CATEGORIES.length);
});
test("community separates published, local and verified device versions", () => {
  assert.equal(compareVersions("1.10.0", "1.9.0"), 1);
  assert.equal(compareVersions("unknown", "1.0.0"), null);
  const state = versionState(
    { id: "x", version: "2.0.0" },
    { version: "1.0.0" },
    { freshness: "live", items: [{ id: "x" }] },
  );
  assert.equal(state.updateAvailable, true);
  assert.equal(state.deviceLabel, "设备 版本未核验");
  assert.equal(versionState({ id: "x" }, null, {}).deviceLabel, "设备未核对");
});
test("favorites retain public metadata only and tolerate corrupt storage", () => {
  const result = updateFavorites([], {
    id: "demo",
    name: "test",
    path: "/private",
    token: "secret",
  });
  assert.equal(result[0].path, undefined);
  assert.equal(result[0].token, undefined);
  assert.deepEqual(updateFavorites(result, result[0]), []);
  assert.deepEqual(readFavorites({ getItem: () => "not json" }), []);
  assert.deepEqual(readFavorites({ getItem: () => '[{"id":"../bad"}]' }), []);
});
test("pending and rejected changes are not shown as published", () => {
  assert.equal(
    publicationStatus({ status: "pending", published: { available: true } }),
    "待审核",
  );
  assert.equal(publicationStatus({ status: "rejected" }), "需修改");
});

test("current catalog favorites remain visible without rewriting storage", () => {
  const saved='[{"id":"city-radio","name":"cached package"}]';
  let writes=0;const storage={getItem:()=>saved,setItem:()=>writes++};
  assert.deepEqual(readFavorites(storage).map(item=>item.id),["city-radio"]);
  assert.equal(writes,0);
});

test("official community versions can replace bundled copies at the same version", () => {
  const work = { id: "city-radio", version: "1.4.1", official: true, contentHash: "a".repeat(64) };
  const bundled = { version: "1.4.1", versionHash: "b".repeat(16), isBundledCopy: true };
  assert.equal(versionState(work, bundled).updateAvailable, true);
  assert.equal(versionState(work, bundled).contentConflict, false);
  assert.equal(versionState(work, { ...bundled, isBundledCopy: false }).contentConflict, true);
  assert.equal(versionState({ ...work, official: false }, bundled).contentConflict, true);
  assert.equal(versionState(work, { ...bundled, version: "1.4.2" }).localNewer, true);
});

test("publication uses formal sources and provenance even for an unknown local capability", () => {
  const local = {id: "custom-mix", version: "1.0.1", libraryPath: "/test/a", isLocal: true,
    valid: false, syncRequirements: {blockedReason: "unknown local capability"}};
  const variant = {...local, libraryPath: "/test/b"};
  const fork = id => ({...local, id, libraryPath: "/test/" + id});
  const ownedUpdate = fork("my-update");
  const items = [local, {sourceAlternatives: [{...local, isLocal:false}, variant]},
    fork("reserved"), fork("official-copy"), fork("hachimo-copy"), fork("downloaded"),
    ownedUpdate, fork("upcoming-todos"), {...fork("bundled"), isBundledCopy:true},
    {...fork("inventory"), isLocal:false}, {...fork("draft"), libraryPath:""}];
  const state = {reservedIds:["reserved"], downloaded:{downloaded:{}, "my-update":{}}};
  const owned = {"my-update": {}};
  assert.deepEqual(publicationCandidates(items,state,owned), [local, variant, ownedUpdate]);
  assert.deepEqual(publicationCandidates(items,null,owned), []);
});

test("only an affirmative server receipt for the selected identity can enable submission", () => {
  const receipt = {id:"my-work", version:"1.0.4", contentHash:"a".repeat(64), files:["component.json"],
    canPublish:true, serverChecked:true};
  const check = change => publicationReceiptError({...receipt, ...change}, "my-work", "1.0.4");
  assert.equal(check({}), "");
  for (const serverChecked of [undefined, null, false, 1, "true"])
    assert.equal(check({serverChecked}), "尚未取得社区预检通过回执，请重新检查。");
  assert.equal(check({canPublish:false,warning:"版本必须递增"}), "版本必须递增");
  for (const change of [{canPublish:undefined},
    {id:"other"}, {version:"1.0.3"}, {contentHash:"short"}, {files:[]}]) assert.ok(check(change));
});

test("editing an old publication preserves distinct text and removes repeated previews", () => {
  assert.equal(publicationDescription({summary: "落子", description: "落子连五获胜"}), "落子连五获胜");
  assert.equal(publicationDescription({summary: "五子棋", description: "落子"}), "五子棋\n\n落子");
  assert.equal(publicationDescription({description: "落子"}), "落子");
});

test("first publication uses authored copy and category; updates use this version's notes", async () => {
  const { publicationFormFields } = await import("./community-model.js");
  const fields = { summary:"钓取鱼群", description:"摇杆上下移动选项", category:"relax", releaseNotes:"增加鱼潮" };
  assert.deepEqual(publicationFormFields({...fields,kind:"game"}), fields);
  assert.deepEqual(publicationFormFields(fields, {...fields,summary:"作者编辑过的介绍",releaseNotes:"上次更新"}),
    {...fields,summary:"作者编辑过的介绍"});
});

test("self-unlist eligibility, status labels, subtitles, and review feedback cover all creation states", () => {
  const firstPending = { id: "a", version: "1.0.0", status: "pending", available: false, summary: "首发待审" };
  const firstRejected = { id: "a", version: "1.0.0", status: "rejected", available: false, summary: "首发驳回", reviewReason: "补充封面" };
  const live = { id: "a", version: "1.0.0", status: "approved", available: true, summary: "已上架摘要", published: { version: "1.0.0", available: true, official: false } };
  const livePending = { id: "a", version: "1.1.0", status: "pending", available: false, summary: "更新", published: { version: "1.0.0", available: true, official: false } };
  const liveRejected = { id: "a", version: "1.1.0", status: "rejected", available: false, reviewReason: "修正文案", published: { version: "1.0.0", available: true, official: false } };
  const officialLive = { id: "stock-watchlist", version: "1.0.0", status: "approved", available: true, published: { version: "1.0.0", available: true, official: true } };
  const authorUnlisted = { id: "a", version: "1.0.0", status: "approved", available: false, afterUnlist: false, published: { version: "1.0.0", available: false, unlistedBy: "author", canRepublish: true } };
  const authorUnlistedCancelled = { id: "a", version: "1.1.0", status: "withdrawn", available: false, afterUnlist: false, reviewReason: "作者已下架作品，待审核更新已取消", published: { version: "1.0.0", available: false, unlistedBy: "author", canRepublish: true } };
  const authorUnlistedAfterOldReject = { id: "a", version: "1.1.0", status: "rejected", available: false, afterUnlist: false, reviewReason: "旧驳回意见", published: { version: "1.0.0", available: false, unlistedBy: "author", canRepublish: true } };
  const authorResubmittedPending = { id: "a", version: "1.2.0", status: "pending", available: false, afterUnlist: true, published: { version: "1.0.0", available: false, unlistedBy: "author", canRepublish: true } };
  const authorResubmittedRejected = { id: "a", version: "1.2.0", status: "rejected", available: false, afterUnlist: true, reviewReason: "请调整配色", published: { version: "1.0.0", available: false, unlistedBy: "author", canRepublish: true } };
  const adminUnlisted = { id: "a", version: "1.0.0", status: "approved", available: false, afterUnlist: false, published: { version: "1.0.0", available: false, unlistedBy: "admin", canRepublish: false } };
  const legacyUnlisted = { id: "a", version: "1.0.0", status: "approved", available: false, published: { version: "1.0.0", available: false } };

  assert.equal(canUnlistPublication(firstPending), false);
  assert.equal(canUnlistPublication(firstRejected), false);
  assert.equal(canUnlistPublication(live), true);
  assert.equal(canUnlistPublication(livePending), true);
  assert.equal(canUnlistPublication(liveRejected), true);
  assert.equal(canUnlistPublication(officialLive), false);
  assert.equal(canUnlistPublication(authorUnlisted), false);
  assert.equal(canUnlistPublication(adminUnlisted), false);

  assert.equal(isAuthorUnlistedPublication(authorUnlisted), true);
  assert.equal(isAdminUnlistedPublication(authorUnlisted), false);
  assert.equal(isAuthorUnlistedPublication(adminUnlisted), false);
  assert.equal(isAdminUnlistedPublication(adminUnlisted), true);
  assert.equal(isAdminUnlistedPublication(legacyUnlisted), true);

  assert.equal(publicationStatus(live), "已上架");
  assert.equal(publicationStatusTone(live), "approved");
  assert.equal(publicationStatus(authorUnlisted), "已下架");
  assert.equal(publicationStatusTone(authorUnlisted), "unlisted");
  assert.equal(publicationStatus(authorUnlistedCancelled), "已下架");
  assert.equal(publicationDisplayVersion(authorUnlistedCancelled), "1.0.0");
  assert.equal(publicationReviewFeedback(authorUnlistedCancelled), "");
  assert.equal(publicationStatus(authorUnlistedAfterOldReject), "已下架");
  assert.equal(publicationDisplayVersion(authorUnlistedAfterOldReject), "1.0.0");
  assert.equal(publicationReviewFeedback(authorUnlistedAfterOldReject), "");
  assert.equal(publicationStatus(authorResubmittedPending), "待审核");
  assert.equal(publicationDisplayVersion(authorResubmittedPending), "1.2.0");
  assert.match(publicationSubtitle(authorResubmittedPending), /原版本 1\.0\.0 已下架.*重新上架/);
  assert.equal(publicationStatus(authorResubmittedRejected), "需修改");
  assert.equal(publicationStatusTone(authorResubmittedRejected), "rejected");
  assert.equal(publicationReviewFeedback(authorResubmittedRejected), "请调整配色");
  assert.match(publicationSubtitle(authorResubmittedRejected), /原版本 1\.0\.0 已下架.*重新提交/);
  assert.match(publicationSubtitle(authorUnlisted), /高于 1\.0\.0/);
  assert.match(publicationSubtitle(adminUnlisted), /联系开发者/);
  assert.equal(publicationSubtitle(livePending), "公开版本仍为 1.0.0");
  assert.equal(publicationReviewFeedback(liveRejected), "修正文案");
  assert.equal(publicationReviewFeedback(firstRejected), "补充封面");
  assert.match(unlistConfirmDescription(live), /从社区广场和设备目录移除.*提交更高版本重新审核/);
  assert.match(unlistConfirmDescription(livePending), /1\.0\.0.*取消当前待审核的 1\.1\.0 更新/);
});
