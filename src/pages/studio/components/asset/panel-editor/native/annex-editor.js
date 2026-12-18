/* global scrui, simcity */
// The stock selected-building command routes grouped hosts to Level Plans.
// Preserve its availability query and layout, but address this popup's host.
(function () {
  var items = simcity.PopupItems, stock = items.kEditBuilding, edit = {}, key;
  for (key in stock) {
    if (Object.prototype.hasOwnProperty.call(stock, key)) edit[key] = stock[key];
  }
  edit.onItemClicked = function (item) {
    var ui = simcity.gGlobalUIHandler;
    if (!ui.mIsEditorEnabled || ui.mIsSpectatorMode) return;
    var popup = ui.mBuildingRolloverManager.mRolloverUI.mBuildingPopupMenu;
    if (!popup || !popup.mUnitRef || popup.mItemInfo.indexOf(item) < 0) return;
    scrui.PostGameCommand(scrui.BuildCommand([
      simcity.kCommandEditBuilding, scrui.RequestStringFromUnitRef(popup.mUnitRef)
    ]));
  };
  items.OpenSCPPanel_editAnnex = edit;
}());
