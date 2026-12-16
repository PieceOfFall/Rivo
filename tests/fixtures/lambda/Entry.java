package sample;

import java.util.*;
import java.util.function.*;

class Note {
    final String text;
    Note(String text) { this.text = text; }
    String title() { return text; }
    String title(String suffix) { return text + suffix; }
}

class Item {
    final String value;
    Item(String value) { this.value = value; }
    Note first() { return new Note(value); }
}

interface View<T> {
    String show(T t);
    default int size() { return 1; }
}

interface NoteView extends View<Note> {}

public class Entry {
    Item item = new Item("F");
    Function<Item, String> renderer = item -> item.first().title();

    static <T> String render(T input, View<T> view) {
        return view.show(input);
    }

    String run(List<Item> items, Map<Item, Note> pairs, Optional<Note> maybe) {
        StringBuilder log = new StringBuilder(renderer.apply(item));
        items.forEach(item -> log.append(item.first().title()));
        items.forEach((Item item) -> log.append(item.first().title()));
        BiFunction<Item, Item, String> combine = (item, other) -> item.value + other.value;
        log.append(combine.apply(items.get(1), items.get(0)));
        items.stream().filter(it -> it.first() != null)
                .map(it -> it.first()).forEach(note -> log.append(note.title()));
        pairs.forEach((user, note) -> log.append(user.first().title()).append(note.title()));
        log.append(pairs.computeIfAbsent(items.get(1), key -> key.first()).title());
        maybe.ifPresent(value -> log.append(value.title()));
        NoteView view = note -> note.title();
        log.append(view.show(new Note("J")));
        log.append(render(new Note("T"), n -> n.title()));
        Function<Item, Function<Note, String>> two = a -> b -> a.first().title() + b.title();
        log.append(two.apply(items.get(1)).apply(new Note("N")));
        items.forEach(u -> maybe.ifPresent(n -> log.append(n.title() + u.first().title())));
        log.append(new Note("!").title("!"));
        return log.toString();
    }

    public static void main(String[] args) {
        Entry entry = new Entry();
        List<Item> items = Arrays.asList(new Item("A"), new Item("B"));
        Map<Item, Note> pairs = new LinkedHashMap<>();
        pairs.put(items.get(0), new Note("C"));
        System.out.print(entry.run(items, pairs, Optional.of(new Note("X"))));
    }
}
