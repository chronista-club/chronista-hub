/**
 * ★ 差し替え境界（spec 06 / design 08）★
 *
 * `/persona` の編集 UI はこの 1 ファイルだけが持つ。外との約束は `PersonaEditorSlotProps`（`value` / `onChange`）だけで、
 * Unison・URL・コピー・保存は `PersonaPage` 側にある。`@chronista-club/creo-character` を取り込むときは、
 * この関数の中身を
 *
 *     <CreoCharacterEditor value={props.value} onChange={props.onChange} />
 *
 * に置き換え（`syncUrlParam` は渡さない: URL は PersonaPage が `?p=` で持つ。形式は互換）、`PersonaPreview.tsx` を消せばよい。
 */
import { For } from "solid-js";
import {
	type CreoPersona,
	type CreoTemperament,
	MAX_NAME_CHARS,
	MAX_SEED,
	MOUTH_STYLES,
	type MouthStyle,
} from "./model";
import { PersonaPreview } from "./PersonaPreview";

export interface PersonaEditorSlotProps {
	value: CreoPersona;
	onChange: (next: CreoPersona) => void;
}

/** modeling-factory `character-catalog.v1.json` の 4 種（Phase 1）。 */
export const CHARACTER_TYPES: readonly { id: string; label: string }[] = [
	{ id: "creo-cloud", label: "Creo Cloud" },
	{ id: "creo-cat", label: "Creo Cat" },
	{ id: "creo-mochi", label: "Creo Mochi" },
	{ id: "creo-star", label: "Creo Star" },
];

const MOUTH_LABEL: Record<MouthStyle, string> = {
	smile: "にっこり",
	cat: "ねこ口",
	line: "まっすぐ",
	dot: "ぽつん",
};

const AXES: readonly { key: keyof CreoTemperament; title: string }[] = [
	{ key: "kimochi", title: "きもち" },
	{ key: "tension", title: "テンション" },
	{ key: "natsuki", title: "なつき" },
];

type ColorPath =
	| ["cloud", "body" | "face" | "back"]
	| ["eye", "iris" | "pupil"]
	| ["mouth", "color"]
	| ["cheek", "color"];

const COLORS: readonly { label: string; path: ColorPath }[] = [
	{ label: "からだ", path: ["cloud", "body"] },
	{ label: "かお", path: ["cloud", "face"] },
	{ label: "うしろ", path: ["cloud", "back"] },
	{ label: "ひとみ", path: ["eye", "iris"] },
	{ label: "瞳孔", path: ["eye", "pupil"] },
	{ label: "くち", path: ["mouth", "color"] },
	{ label: "ほっぺ", path: ["cheek", "color"] },
];

export function PersonaEditorSlot(props: PersonaEditorSlotProps) {
	const v = () => props.value;
	const patch = (fn: (draft: CreoPersona) => void) => {
		const next = structuredClone(v());
		fn(next);
		props.onChange(next);
	};
	const color = (path: ColorPath) => {
		const [g, k] = path;
		return (v().style[g] as Record<string, unknown>)[k] as string;
	};

	return (
		<div class="hub-persona-editor" data-testid="persona-editor">
			<PersonaPreview persona={v()} />
			<div class="hub-persona-fields">
				<label class="hub-field">
					<span>なまえ</span>
					<input
						class="creo-input"
						data-testid="persona-name"
						maxlength={MAX_NAME_CHARS}
						value={v().name}
						onInput={(e) => {
							const name = e.currentTarget.value;
							patch((d) => {
								d.name = name;
							});
						}}
					/>
				</label>
				<label class="hub-field">
					<span>タイプ</span>
					<select
						class="creo-input"
						data-testid="persona-type"
						value={v().typeId}
						onChange={(e) => {
							const typeId = e.currentTarget.value;
							patch((d) => {
								d.typeId = typeId;
							});
						}}
					>
						<For each={CHARACTER_TYPES}>
							{(t) => <option value={t.id}>{t.label}</option>}
						</For>
					</select>
				</label>
				<label class="hub-field">
					<span>くちの形</span>
					<select
						class="creo-input"
						data-testid="persona-mouth-style"
						value={v().style.mouth.style}
						onChange={(e) => {
							const m = e.currentTarget.value as MouthStyle;
							patch((d) => {
								d.style.mouth.style = m;
							});
						}}
					>
						<For each={MOUTH_STYLES}>
							{(m) => <option value={m}>{MOUTH_LABEL[m]}</option>}
						</For>
					</select>
				</label>
				<div class="hub-persona-colors">
					<For each={COLORS}>
						{(c) => (
							<label class="hub-field hub-field-color">
								<span>{c.label}</span>
								<input
									type="color"
									data-testid={`persona-color-${c.path.join("-")}`}
									value={color(c.path).toLowerCase()}
									onInput={(e) => {
										const hex = e.currentTarget.value;
										patch((d) => {
											const [g, k] = c.path;
											(d.style[g] as Record<string, unknown>)[k] = hex;
										});
									}}
								/>
							</label>
						)}
					</For>
				</div>
				<For each={AXES}>
					{(a) => (
						<label class="hub-field">
							<span>
								{a.title}{" "}
								<span class="hub-muted">
									{v().temperament[a.key].toFixed(2)}
								</span>
							</span>
							<input
								type="range"
								min="0"
								max="1"
								step="0.01"
								data-testid={`persona-${a.key}`}
								value={v().temperament[a.key]}
								onInput={(e) => {
									const n = Number(e.currentTarget.value);
									patch((d) => {
										d.temperament[a.key] = Math.min(1, Math.max(0, n));
									});
								}}
							/>
						</label>
					)}
				</For>
				<label class="hub-field">
					<span>seed</span>
					<input
						class="creo-input"
						type="number"
						min="0"
						max={MAX_SEED}
						step="1"
						data-testid="persona-seed"
						value={v().seed}
						onInput={(e) => {
							const n = Number(e.currentTarget.value);
							if (!Number.isInteger(n) || n < 0 || n > MAX_SEED) return;
							patch((d) => {
								d.seed = n;
							});
						}}
					/>
				</label>
			</div>
		</div>
	);
}
