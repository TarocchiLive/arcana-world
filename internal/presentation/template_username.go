package presentation

import (
	"text/template"
	"text/template/parse"

	"arcana-world/internal/danmaku"
	"arcana-world/internal/ipc/wire"
	"arcana-world/internal/overlay"
)

type outputTemplate struct {
	*template.Template
	withMetadata *template.Template
}

func (t outputTemplate) execute(out *boundedOutput, data eventData) error {
	if data.overlayOutput != nil && t.withMetadata != nil {
		return t.withMetadata.Execute(out, data)
	}
	return t.Execute(out, data)
}

func withOverlayMetadata(t *template.Template) outputTemplate {
	out := outputTemplate{Template: t}
	tree := t.Tree.Copy()
	if markOverlayActions(tree.Root, "", detailSpeakerField(t.Name())) {
		out.withMetadata = template.Must(template.New(t.Name()).AddParseTree(t.Name(), tree))
	}
	return out
}

// 只跟踪直接输出昵称或正文的动作；不改写值、分支条件、字面量和其他字段。
func markOverlayActions(list *parse.ListNode, dotMethod, speakerField string) bool {
	if list == nil {
		return false
	}
	marked := false
	for _, node := range list.Nodes {
		switch n := node.(type) {
		case *parse.ActionNode:
			if method := overlayMarkMethod(n.Pipe, dotMethod, speakerField); method != "" {
				n.Pipe = &parse.PipeNode{NodeType: parse.NodePipe, Cmds: []*parse.CommandNode{{
					NodeType: parse.NodeCommand,
					Args: []parse.Node{
						&parse.VariableNode{NodeType: parse.NodeVariable, Ident: []string{"$", method}}, n.Pipe,
					},
				}}}
				marked = true
			}
		case *parse.IfNode:
			marked = markOverlayActions(n.List, dotMethod, speakerField) || marked
			marked = markOverlayActions(n.ElseList, dotMethod, speakerField) || marked
		case *parse.WithNode:
			method := overlayMarkMethod(n.Pipe, dotMethod, speakerField)
			marked = markOverlayActions(n.List, method, speakerField) || marked
			marked = markOverlayActions(n.ElseList, dotMethod, speakerField) || marked
		}
	}
	return marked
}

func overlayMarkMethod(pipe *parse.PipeNode, dotMethod, speakerField string) string {
	if len(pipe.Cmds) != 1 {
		return ""
	}
	args := pipe.Cmds[0].Args
	var path []string
	switch n := args[0].(type) {
	case *parse.DotNode:
		return dotMethod
	case *parse.PipeNode:
		return overlayMarkMethod(n, dotMethod, speakerField)
	case *parse.FieldNode:
		path = n.Ident
	case *parse.VariableNode:
		path = n.Ident[1:]
	}
	if len(path) != 1 {
		return ""
	}
	switch path[0] {
	case "User":
		// 详情事件的 .User 只是默认称谓，真正的昵称由 .F 读取。
		if speakerField == "" {
			return "MarkUsername"
		}
	case "Text":
		return "MarkBody"
	case "F":
		if args[1].(*parse.StringNode).Text == speakerField {
			return "MarkUsername"
		}
	}
	return ""
}

// MarkUsername 不修改输出，只记录本次执行的第一个昵称区间。
func (d eventData) MarkUsername(value string) string {
	out := d.overlayOutput
	if out.trackName && out.name[1] == 0 && value != "" {
		out.name = [2]int{out.Len(), out.Len() + len(value)}
	}
	return value
}

// MarkBody 只在模板实际输出正文的区间内匹配平台提供的表情。
func (d eventData) MarkBody(value string) string {
	out := d.overlayOutput
	if !out.pictures || out.emptyBody || len(d.Emotes) == 0 || len(out.emotes) == overlay.MaxEmotesPerLine {
		return value
	}
	base := out.Len()
	if d.Emotes[0].Label == "" {
		out.emotes = append(out.emotes, &wire.OverlayEmote{Start: int32(base), End: int32(base + len(value)), Asset: d.Emotes[0].URL})
		return value
	}
	for span, emote := range danmaku.MatchEmotes(value, d.Emotes) {
		out.emotes = append(out.emotes, &wire.OverlayEmote{Start: int32(base + span[0]), End: int32(base + span[1]), Asset: emote.URL})
		if len(out.emotes) == overlay.MaxEmotesPerLine {
			break
		}
	}
	return value
}
