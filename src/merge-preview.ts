// The confirmation shown before a merge batch: what each repo will merge and what happens after.
import path from 'node:path';
import type {MergePlan} from './git.ts';
import {t} from './i18n.ts';

export interface MergePreviewOptions {
  /** Each repo returns to the branch it had checked out once its merges succeed. */
  returnToBranch: boolean;
  /** Display names of repos left out of Merge all. */
  skipped?: readonly string[];
}
export function mergePreview(plans: readonly MergePlan[], options: MergePreviewOptions): {title: string; lines: string[]} {
  const skipped = options.skipped || [];
  const lines = [t('Đã fetch và đồng bộ local. Nhánh đích theo từng repo:'), '',
    ...plans.flatMap(plan => [`${path.basename(plan.path)} → ${plan.target}`, plan.path,
      ...plan.sources.map(b => t`  ${b.commits ? '→' : '✓'} ${b.name}  · ${b.commits} commit chưa có trong ${plan.target}`), '']),
    t('Thứ tự: tên nhánh tăng dần. Số commit có thể chồng lặp giữa các nhánh.'),
    options.returnToBranch ? t('Mỗi repo chuyển sang nhánh đích để merge rồi quay lại nhánh đang làm; nếu xung đột thì dừng ở nhánh đích.')
      : t('Mỗi repo sẽ chuyển sang nhánh đích hiển thị ở trên và giữ tại đó.'),
    ...(skipped.length ? [t`Bỏ qua ${skipped.length} repo mới thêm, chưa tham gia Merge tất cả: ${skipped.join(', ')} (Space ở Workspace để thêm).`] : []),
    t('Xung đột sẽ dừng cả batch. Các merge đã thành công vẫn được giữ.'),
    t('Không push.')];
  return {title: `MERGE ${plans.length} REPO → ${[...new Set(plans.map(plan => plan.target))].join(', ')}`, lines};
}
