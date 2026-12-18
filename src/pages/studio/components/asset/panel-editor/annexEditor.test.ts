import { runInNewContext } from 'node:vm';
import { expect, it, vi } from 'vitest';
import script from './native/annex-editor.js?raw';

it('opens the normal editor for the current grouped host only', () => {
  const stock = { iconPath: 'edit', closeMenu: true, initTest: vi.fn(), onItemClicked: vi.fn() };
  const items: Record<string, typeof stock> = { kEditBuilding: stock };
  const item = {};
  const popup = { mUnitRef: { slot: 17 }, mItemInfo: [item] };
  const ui = {
    mIsEditorEnabled: true,
    mIsSpectatorMode: false,
    mBuildingRolloverManager: { mRolloverUI: { mBuildingPopupMenu: popup } },
  };
  const post = vi.fn();
  runInNewContext(script, {
    simcity: { PopupItems: items, gGlobalUIHandler: ui, kCommandEditBuilding: 'editBuilding' },
    scrui: {
      BuildCommand: (parts: string[]) => parts.join(' '),
      PostGameCommand: post,
      RequestStringFromUnitRef: (ref: { slot: number }) => String(ref.slot),
    },
  });
  const edit = items.OpenSCPPanel_editAnnex;
  expect(edit.initTest).toBe(stock.initTest);
  expect(edit.closeMenu).toBe(true);
  expect(edit.iconPath).toBe(stock.iconPath);
  edit.onItemClicked(item);
  expect(post).toHaveBeenCalledWith('editBuilding 17');
  popup.mUnitRef = { slot: 42 };
  popup.mItemInfo = [{}];
  edit.onItemClicked(item);
  ui.mIsEditorEnabled = false;
  edit.onItemClicked(popup.mItemInfo[0]);
  ui.mIsEditorEnabled = true;
  ui.mIsSpectatorMode = true;
  edit.onItemClicked(popup.mItemInfo[0]);
  expect(post).toHaveBeenCalledTimes(1);
  expect(stock.onItemClicked).not.toHaveBeenCalled();
});
