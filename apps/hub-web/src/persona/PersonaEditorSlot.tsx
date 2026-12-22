/**
 * ★ 差し替え境界（spec 06 / design 08）★
 *
 * `/persona` の編集 UI はこの 1 ファイルだけが持つ。外との約束は `PersonaEditorSlotProps`（`value` / `onChange`）だけで、
 * Unison・URL（`?p=`）・コピー・保存は `PersonaPage` 側にある。中身は `@chronista-club/creo-character` の
 * `<CreoCharacterEditor />`（4 種カタログ＋気質・表情・SVG フォールバック）。
 *
 * - `syncUrlParam` は渡さない（URL は PersonaPage が `?p=` で持つ。形式は互換）。`onSave` も渡さない（保存は PersonaPage）。
 * - v0.1.0 は名前を UTF-16 単位で 64 に丸め、`style.name` を追従させない。Hub に送る前に `fitNameForHub` で
 *   code point 単位に切り直し、`style.name` を揃える（v0.1.1 で直れば、ここは素通しになる）。
 */
import type { CreoPersona as CharacterPersona } from "@chronista-club/creo-character";
import { CreoCharacterEditor } from "@chronista-club/creo-character/solid";
import { type CreoPersona, fitNameForHub } from "./model";

export interface PersonaEditorSlotProps {
	value: CreoPersona;
	onChange: (next: CreoPersona) => void;
}

export function PersonaEditorSlot(props: PersonaEditorSlotProps) {
	return (
		<div class="hub-persona-editor" data-testid="persona-editor">
			<CreoCharacterEditor
				value={props.value as CharacterPersona}
				onChange={(next) => props.onChange(fitNameForHub(next as CreoPersona))}
			/>
		</div>
	);
}
