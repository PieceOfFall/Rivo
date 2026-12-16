package dispatch;
class Store {
    Store(){}
    String loadCart(String name){ return name.trim(); }
    String loadCart(int id){ return "cart"; }
    void loadCartLater(){}
    void closeCart(){ loadCart(1); }
    static class Item { int itemCode(){ return 0; } }
}
class RemoteStore {
    RemoteStore(){}
    void loadCart(){}
    void reloadCart(){}
    static class Item { int itemCode(){ return 1; } }
}
class StoreService {
    void loadCart(){}
    void open(){ new Store().closeCart(); }
}
