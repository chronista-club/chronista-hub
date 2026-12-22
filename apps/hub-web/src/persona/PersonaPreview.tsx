import { For } from "solid-js";
import type { CreoPersona, MouthStyle } from "./model";

/** 雲のふくらみ（中心 x, y, 半径）。seed で少しだけ揺らす。 */
function puffs(seed: number): [number, number, number][] {
	let a = seed >>> 0;
	const rnd = () => {
		a = (a + 0x6d2b79f5) >>> 0;
		let t = a;
		t = Math.imul(t ^ (t >>> 15), t | 1);
		t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
		return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
	};
	const base: [number, number, number][] = [
		[60, 70, 30],
		[90, 55, 34],
		[125, 60, 32],
		[150, 80, 26],
		[40, 92, 24],
	];
	return base.map(([x, y, r]) => [
		x + (rnd() - 0.5) * 6,
		y + (rnd() - 0.5) * 6,
		r,
	]);
}

function mouthPath(style: MouthStyle, size: number): string {
	const w = 10 + size * 30;
	const x0 = 100 - w / 2;
	const x1 = 100 + w / 2;
	switch (style) {
		case "smile":
			return `M${x0} 112 Q100 ${112 + w / 2} ${x1} 112`;
		case "cat":
			return `M${x0} 112 Q${100 - w / 4} 120 100 112 Q${100 + w / 4} 120 ${x1} 112`;
		case "line":
			return `M${x0} 114 L${x1} 114`;
		case "dot":
			return "M99 114 L101 114";
	}
}

/**
 * 依存ゼロの軽い SVG プレビュー（WebGL 無し・動き無し）。`@chronista-club/creo-character` の
 * `<CreoCharacterSvg />` に差し替えるまでのつなぎ。色と顔の配置だけを写す。
 */
export function PersonaPreview(props: { persona: CreoPersona }) {
	const st = () => props.persona.style;
	const eye = (x: number) => (
		<>
			<circle cx={x} cy={92} r={4 + st().eye.size * 30} fill={st().eye.iris} />
			<circle
				cx={x}
				cy={92}
				r={1 + st().eye.pupilSize * 60}
				fill={st().eye.pupil}
			/>
			<circle
				cx={x + 2}
				cy={89}
				r={1.6}
				fill="#ffffff"
				fill-opacity={st().eye.highlightOpacity}
			/>
		</>
	);
	return (
		<svg
			class="hub-persona-preview"
			viewBox="0 0 200 160"
			role="img"
			aria-label={`${props.persona.name} のプレビュー`}
			data-testid="persona-preview"
		>
			<g fill={st().cloud.back} fill-opacity="0.85">
				<For each={puffs(props.persona.seed)}>
					{([x, y, r]) => <circle cx={x + 8} cy={y + 6} r={r} />}
				</For>
			</g>
			<g fill={st().cloud.body} data-testid="persona-body">
				<For each={puffs(props.persona.seed)}>
					{([x, y, r]) => <circle cx={x} cy={y} r={r} />}
				</For>
				<ellipse cx={100} cy={100} rx={62} ry={40} />
			</g>
			<ellipse cx={100} cy={100} rx={42} ry={28} fill={st().cloud.face} />
			<circle
				cx={74}
				cy={106}
				r={7}
				fill={st().cheek.color}
				fill-opacity={st().cheek.opacity}
			/>
			<circle
				cx={126}
				cy={106}
				r={7}
				fill={st().cheek.color}
				fill-opacity={st().cheek.opacity}
			/>
			{eye(84)}
			{eye(116)}
			<path
				d={mouthPath(st().mouth.style, st().mouth.size)}
				fill="none"
				stroke={st().mouth.color}
				stroke-width="2.5"
				stroke-linecap="round"
				data-testid="persona-mouth"
				data-mouth={st().mouth.style}
			/>
		</svg>
	);
}
