using System;
using System.IO;
using System.Windows.Forms;
using Microsoft.Web.WebView2.WinForms;
using Microsoft.Web.WebView2.Core;

class Player : Form {
    readonly WebView2 view = new WebView2();
    string token;
    const string Home = "https://localhost/";
    [STAThread] static void Main() { Application.Run(new Player()); }
    Player() {
        ShowInTaskbar=false;
        Opacity=0;
        FormBorderStyle=FormBorderStyle.None;
        Controls.Add(view);
        Shown+=Start;
    }
    static void Send(string message) { Console.WriteLine(message); Console.Out.Flush(); }
    async void Start(object sender, EventArgs args) {
        try {
            token=await System.Threading.Tasks.Task.Run(()=>Console.ReadLine());
            if(String.IsNullOrEmpty(token)){Close();return;}
            var options=new CoreWebView2EnvironmentOptions("--autoplay-policy=no-user-gesture-required");
            var folder=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"Spotify from Rust","Playback");
            var env=await CoreWebView2Environment.CreateAsync(null,folder,options);
            await view.EnsureCoreWebView2Async(env);
            var core=view.CoreWebView2;
            core.Settings.AreDevToolsEnabled=false;
            core.NewWindowRequested+=(s,e)=>e.Handled=true;
            core.NavigationStarting+=(s,e)=>e.Cancel=e.Uri!=Home;
            core.PermissionRequested+=(s,e)=>e.State=CoreWebView2PermissionState.Deny;
            var html=File.ReadAllText(Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"player.html")).Replace("VOLUME",Environment.GetCommandLineArgs().Length>1?"0":"0.35");
            core.AddWebResourceRequestedFilter(Home+"*",CoreWebView2WebResourceContext.All);
            core.WebResourceRequested+=(s,e)=>{
                if(e.Request.Uri==Home)e.Response=env.CreateWebResourceResponse(new MemoryStream(System.Text.Encoding.UTF8.GetBytes(html)),200,"OK","Content-Type: text/html; charset=utf-8\r\nCache-Control: no-store");
            };
            core.WebMessageReceived+=(s,e)=>{
                if(e.Source!=Home)return;
                var m=e.TryGetWebMessageAsString();
                if(m=="token")core.PostWebMessageAsString(token);
                else if(System.Text.RegularExpressions.Regex.IsMatch(m,@"^(ready [a-zA-Z0-9]{16,128}|progress [0-9]+|auth|account|playback|init|gesture|offline)$"))Send(m);
            };
            core.Navigate(Home);
            string next;
            while((next=await System.Threading.Tasks.Task.Run(()=>Console.ReadLine()))!=null)token=next;
        }catch(Exception){Send("init");}
        Close();
    }
}
