import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { defineConfig, type DefaultTheme } from 'vitepress';
import { tabsMarkdownPlugin } from 'vitepress-plugin-tabs';

// 发布到 https://tarocchilive.github.io/arcana-world/。
const base = '/arcana-world/';
const repoURL = 'https://github.com/TarocchiLive/arcana-world';

// 侧边栏分组：[路径, 标题]。
const groups: { text: string; items: [string, string][] }[] = [
	{
		text: '开始使用',
		items: [
			['guide/install', '安装与升级'],
			['guide/start', '第一次开播'],
			['guide/live', '停播、退出与轻量模式'],
			['guide/terminal', '终端界面'],
		],
	},
	{
		text: '功能',
		items: [
			['features/room', '直播间设置'],
			['features/obs', 'OBS 与推流'],
			['features/chat', '弹幕、观众与屏蔽词'],
			['features/overlay', '弹幕浮层'],
			['features/overlay-gnome', 'GNOME 上的浮层'],
			['features/tts', '语音播报'],
			['features/templates', '自定义文字'],
			['features/websocket', 'WebSocket 广播'],
		],
	},
	{
		text: '参考',
		items: [
			['reference/cli', '命令行参数'],
			['reference/data', '数据与重置'],
			['reference/troubleshooting', '常见问题'],
		],
	},
	{
		text: '参与',
		items: [['development/', '参与项目']],
	},
];

// GitHub Pages 没有服务端跳转，为已删除的页面写出静态跳转页。
const redirects: Record<string, string> = {
	'guide/introduction': '',
	'guide/start-gui': 'guide/start',
	'guide/start-tui': 'guide/start',
	'features/blocklist': 'features/chat#blocklist',
};

function writeRedirects(outDir: string) {
	for (const [from, to] of Object.entries(redirects)) {
		const target = base + to;
		const file = join(outDir, `${from}.html`);
		mkdirSync(dirname(file), { recursive: true });
		writeFileSync(
			file,
			`<!doctype html>
<html lang="zh-CN">
<meta charset="utf-8">
<title>页面已移动</title>
<meta http-equiv="refresh" content="0; url=${target}">
<link rel="canonical" href="https://tarocchilive.github.io${target}">
<p>页面已移动到<a href="${target}">新地址</a>。</p>
</html>
`,
		);
	}
}

const sidebar: DefaultTheme.SidebarItem[] = groups.map((group) => ({
	text: group.text,
	items: group.items.map(([path, text]) => ({ text, link: `/${path}` })),
}));

const nav: DefaultTheme.NavItem[] = [
	{ text: '开始使用', link: '/guide/install', activeMatch: '^/guide/' },
	{ text: '功能', link: '/features/room', activeMatch: '^/features/' },
	{ text: '常见问题', link: '/reference/troubleshooting', activeMatch: '^/reference/' },
	{ text: '下载', link: `${repoURL}/releases/latest` },
];

export default defineConfig({
	base,
	srcDir: 'src',
	outDir: 'dist',
	cleanUrls: true,
	lastUpdated: true,
	markdown: { config: (md) => void md.use(tabsMarkdownPlugin) },
	buildEnd: ({ outDir }) => writeRedirects(outDir),
	title: 'Arcana World',
	head: [
		['link', { rel: 'icon', type: 'image/webp', href: `${base}images/arcana-world-icon.webp` }],
		['meta', { name: 'theme-color', content: '#6c4ee0' }],
	],
	lang: 'zh-CN',
	description: '跨平台的 bilibili 直播姬 + 弹幕姬：扫码登录、连接 OBS 开播，弹幕浮层与语音播报。',
	themeConfig: {
		logo: '/images/arcana-world-icon.webp',
		socialLinks: [{ icon: 'github', link: repoURL }],
		nav,
		sidebar,
		editLink: { pattern: `${repoURL}/edit/main/website/src/:path`, text: '在 GitHub 上编辑此页' },
		lastUpdated: { text: '最后更新' },
		outline: { label: '本页目录', level: [2, 3] },
		docFooter: { prev: '上一页', next: '下一页' },
		darkModeSwitchLabel: '外观',
		lightModeSwitchTitle: '切换到浅色模式',
		darkModeSwitchTitle: '切换到深色模式',
		sidebarMenuLabel: '菜单',
		returnToTopLabel: '返回顶部',
		notFound: { title: '页面未找到', quote: '', linkLabel: '返回首页', linkText: '返回首页' },
		footer: { message: '基于 GPL-3.0-only 许可发布', copyright: 'Arcana World' },
		search: {
			provider: 'local',
			options: {
				translations: {
					button: { buttonText: '搜索', buttonAriaLabel: '搜索' },
					modal: {
						displayDetails: '显示详情',
						resetButtonTitle: '清除查询',
						backButtonTitle: '关闭搜索',
						noResultsText: '没有找到结果',
						footer: { selectText: '选择', navigateText: '切换', closeText: '关闭' },
					},
				},
			},
		},
	},
});
