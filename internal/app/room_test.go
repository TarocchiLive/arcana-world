package app

import (
	"fmt"
	"net/http"
	"net/http/httptest"
	"slices"
	"testing"

	"arcana-world/internal/bili"
	"arcana-world/internal/domain"
	"arcana-world/internal/store"
)

func TestRecentAreasOnlyUseCurrentDirectory(t *testing.T) {
	all := []domain.Area{{ID: 1, Name: "one"}, {ID: 1, Name: "alias"}, {ID: 2, Name: "two"}, {ID: 3, Name: "three"}}
	remote := []domain.Area{{ID: 3}, {ID: 1}}
	local := []domain.Area{{ID: 1}, {ID: 10, Name: "removed"}, {ID: 2, Name: "stale"}}
	got := areaCatalog(all, remote, local)
	if !slices.Equal(got.Recent, []domain.Area{{ID: 3, Name: "three"}, {ID: 1, Name: "one"}, {ID: 2, Name: "two"}}) || len(got.All) != 3 {
		t.Fatalf("stale or duplicate category in selection: %+v", got)
	}
}

func TestViewerMatchRejectsAmbiguousNameOrUID(t *testing.T) {
	users := []bili.RoomUser{{UID: 42, Name: "Alice"}, {UID: 12, Name: "42"}}
	if _, err := matchViewer(users, "42"); err == nil {
		t.Fatal("accepted a name and UID identifying different viewers")
	}
	if match, err := matchViewer(users, "12"); err != nil || match.UID != 12 {
		t.Fatal("did not select the only exact match")
	}
}

func TestSaveRoomKeepsCommittedFieldsAfterTagRejection(t *testing.T) {
	storage, err := store.Open(t.TempDir(), store.Options{CredentialBackend: "memory"})
	if err != nil {
		t.Fatal(err)
	}
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/xlive/app-blink/v1/preLive/UpdatePreLiveInfo":
			if r.FormValue("title") != "new" {
				t.Error("title was not normalized")
			}
		case "/xlive/app-blink/v1/room/AnnounceCommit":
			if err := r.ParseForm(); err != nil || !r.PostForm.Has("content") || r.PostForm.Get("content") != "" {
				t.Error("explicit announcement clear was not submitted")
			}
		case "/xlive/app-blink/v1/liveTagService/DeleteLiveTag":
			if r.FormValue("tag_id") != "7" {
				t.Error("removed an unselected tag")
			}
		case "/xlive/app-blink/v1/liveTagService/AddLiveTag":
			if r.FormValue("tag_content") != "rejected" {
				t.Error("re-added an unchanged tag")
			}
			fmt.Fprint(w, `{"code":10007}`)
			return
		case "/xlive/app-blink/v1/liveTagService/GetLiveTags":
			fmt.Fprint(w, `{"code":0,"data":{"tags":[{"tag_id":8,"tag_content":"kept"},{"tag_id":9,"tag_content":"external"}]}}`)
			return
		default:
			t.Errorf("unexpected request after partial failure: %s", r.URL.Path)
		}
		fmt.Fprint(w, `{"code":0}`)
	}))
	defer server.Close()
	client, err := bili.New("direct", "")
	if err != nil {
		t.Fatal(err)
	}
	client.LiveBase = server.URL
	client.SetAccount(domain.Account{Cookies: map[string]string{"SESSDATA": "session", "bili_jct": "csrf"}})
	session := New(storage, nil, client)
	defer session.Release(client)
	room := domain.Room{ID: 1, Title: "old", Announcement: "old", Tags: []domain.RoomTag{{ID: 7, Content: "remove"}, {ID: 8, Content: "kept"}}}
	result, err := session.SaveRoom(t.Context(), client, &room, RoomChanges{
		Title: new(" new "), Announcement: new(""), Tags: new("kept，rejected"), Delay: new(int32(0)),
	})
	if err == nil || result.Delay != nil {
		t.Fatal("rejection did not stop the remaining edits")
	}
	if room.Title != "new" || room.Announcement != "" || !slices.Equal(storage.Config().RecentTitles, []string{"new"}) {
		t.Fatal("lost earlier successful changes")
	}
	if !slices.Equal(room.Tags, []domain.RoomTag{{ID: 8, Content: "kept"}, {ID: 9, Content: "external"}}) {
		t.Fatalf("expected actual tags after rejection, got %v", room.Tags)
	}
}
