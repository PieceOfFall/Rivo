package api;
public record Results(Hidden result, hidden.Detail detail){
    public Results {}
    public Hidden expose(){return result;}
    public hidden.Detail read(){return detail;}
}
