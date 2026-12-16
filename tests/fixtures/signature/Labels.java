package test;

class Labels implements Api {
    @Override public String label(String text, int key, int ignored) {
        return text + key;
    }

    String label(int number) {
        return String.valueOf(number);
    }
}
