"""Navigation and deletion must share the existing visibility policy."""
from pathlib import Path
import subprocess
ROOT=Path(__file__).resolve().parents[1]

def test_hidden_legacy_entry_cannot_be_the_removal_fallback(tmp_path):
    code=(ROOT/'main/pet_p4_miniapp.c').read_text()
    helpers=(code[code.index('static bool catalog_id_visible('):code.index('static size_t catalog_visible_count(')]
             + code[code.index('static int catalog_visible_preferred_in('):code.index('static bool catalog_entry_visible(')])
    source=tmp_path/'visible.c';exe=tmp_path/'visible'
    source.write_text('''#include <stdbool.h>
#include <stddef.h>
#include <string.h>
#include <assert.h>
typedef struct {char widget_id[48]; unsigned resource_state;} miniapp_catalog_item_t;
'''+helpers+'''
int main(void){
 miniapp_catalog_item_t next[3]={{.widget_id="music-player"},{.widget_id="first-visible"},{.widget_id="second-visible"}};
 assert(catalog_visible_preferred_in(next,3,0)==1);
 assert(catalog_visible_preferred_in(next,3,2)==2);
 assert(catalog_visible_preferred_in(next,3,99)==1);
 assert(catalog_visible_preferred_in(next,1,0)==-1);
 assert(catalog_visible_preferred_in(next,0,-1)==-1);
 miniapp_catalog_item_t merged[2]={{.widget_id="upcoming-todos"},{.widget_id="hachimi-notes"}};
 assert(catalog_visible_preferred_in(merged,2,0)==1);
 assert(!catalog_item_visible(&merged[0]));
 next[0].resource_state=1; /* hidden */
 next[1].resource_state=3; /* damaged */
 next[2].resource_state=1;
 assert(catalog_removal_replacement(next,3,0)==2);
 next[2].resource_state=2; /* bootstrap */
 assert(catalog_removal_replacement(next,3,2)==-1);
 next[1].resource_state=1;
 assert(catalog_removal_replacement(next,3,2)==1);
 assert(catalog_removal_replacement(next,0,0)==-1);
 return 0;
}''')
    subprocess.run(['cc','-std=c11','-Wall','-Wextra','-Werror','-fsanitize=address,undefined',str(source),'-o',str(exe)],check=True)
    subprocess.run([str(exe)],check=True)
    remove=code[code.index('static bool remove_component('):]
    assert 'catalog_removal_replacement(next_catalog,next_count,next_selected)' in remove
